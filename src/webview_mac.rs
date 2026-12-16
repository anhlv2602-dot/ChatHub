use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::service::ServiceId;
use crate::url_guard::sanitize_download_path_with_reserved;

#[derive(Debug, Clone)]
pub struct PreviewDownloadResult {
    pub request_id: u64,
    pub service: ServiceId,
    pub temp_path: PathBuf,
    pub title_hint: Option<String>,
    pub success: bool,
}

pub type PreviewDownloadCompleteCallback = Box<dyn Fn(PreviewDownloadResult) + 'static>;

#[derive(Debug, Clone)]
pub struct ArchiveMediaDownloadResult {
    pub job_id: u64,
    pub service: ServiceId,
    pub temp_path: PathBuf,
    pub success: bool,
}

pub type ArchiveMediaDownloadCallback = Box<dyn Fn(ArchiveMediaDownloadResult) + 'static>;

const DOWNLOAD_RESERVATION_TTL: Duration = Duration::from_secs(30 * 60);

fn in_flight_downloads() -> &'static Mutex<HashMap<PathBuf, Instant>> {
    static MAP: OnceLock<Mutex<HashMap<PathBuf, Instant>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn default_downloads_dir() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Downloads"))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    })
}

/// Reserves a unique, sanitized path inside `~/Downloads` so concurrent downloads
/// with identical filenames never collide with `NSFileWriteFileExistsError`.
pub fn reserve_download_destination(raw_name: &str) -> PathBuf {
    let dir = default_downloads_dir();
    let _ = std::fs::create_dir_all(&dir);
    let now = Instant::now();

    if let Ok(mut map) = in_flight_downloads().lock() {
        map.retain(|_, ts| now.duration_since(*ts) <= DOWNLOAD_RESERVATION_TTL);
        let reserved: HashSet<PathBuf> = map.keys().cloned().collect();
        let dest = sanitize_download_path_with_reserved(&dir, raw_name, &reserved);
        map.insert(dest.clone(), now);
        return dest;
    }

    let empty = HashSet::new();
    sanitize_download_path_with_reserved(&dir, raw_name, &empty)
}

pub fn release_download_destination(path: &Path) {
    if let Ok(mut map) = in_flight_downloads().lock() {
        map.remove(path);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::Arc;

    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
    use objc2::{define_class, msg_send, DeclaredClass, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSToolbar, NSWindowToolbarStyle, NSWorkspace,
        NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidWakeNotification,
    };
    use objc2_foundation::{
        MainThreadMarker, NSActivityOptions, NSArray, NSData, NSDate, NSError, NSHTTPURLResponse,
        NSNotification, NSNotificationCenter, NSObjectProtocol, NSOperationQueue, NSProcessInfo,
        NSString, NSURL, NSURLRequest, NSURLResponse,
    };
    use objc2_web_kit::{
        WKDownload, WKDownloadDelegate, WKDownloadRedirectPolicy, WKNavigation, WKNavigationAction,
        WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
        WKNavigationResponsePolicy, WKWebView, WKWebsiteDataRecord, WKWebsiteDataStore,
    };
    use wry::WebViewExtMacOS;

    use super::{
        release_download_destination, reserve_download_destination, ArchiveMediaDownloadCallback,
        ArchiveMediaDownloadResult, PreviewDownloadCompleteCallback, PreviewDownloadResult,
    };
    use crate::image_viewer::MAX_HTTP_IMAGE_BYTES;
    use crate::service::ServiceId;
    use crate::url_guard::{is_allowed_image_preview_url, is_allowed_subframe_url};

    pub type NavFailureCallback = Box<dyn Fn(ServiceId, bool, isize, String) + 'static>;
    pub type DownloadCompleteCallback = Box<dyn Fn(ServiceId, Option<String>, bool) + 'static>;

    fn is_ignorable_navigation_error(domain: &str, code: isize) -> bool {
        // NSURLErrorCancelled (-999)
        if domain == "NSURLErrorDomain" && code == -999 {
            return true;
        }
        // WebKitErrorFrameLoadInterruptedByPolicyChange (102) or PlugInWillHandleLoad (204)
        if domain == "WebKitErrorDomain" && (code == 102 || code == 204) {
            return true;
        }
        false
    }

    enum DownloadTask {
        UserDownload {
            label: String,
            dest: std::path::PathBuf,
        },
        PreviewImage {
            request_id: u64,
            service: ServiceId,
            dest_tmp: std::path::PathBuf,
            title_hint: Option<String>,
        },
        ArchiveMedia {
            job_id: u64,
            service: ServiceId,
            dest_tmp: std::path::PathBuf,
        },
    }

    pub struct ChatHubDownloadDelegateIvars {
        service: ServiceId,
        on_complete: DownloadCompleteCallback,
        on_preview_complete: PreviewDownloadCompleteCallback,
        on_archive_media_complete: ArchiveMediaDownloadCallback,
        tasks: RefCell<HashMap<usize, DownloadTask>>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = ChatHubDownloadDelegateIvars]
        pub struct ChatHubDownloadDelegate;

        unsafe impl NSObjectProtocol for ChatHubDownloadDelegate {}

        unsafe impl WKDownloadDelegate for ChatHubDownloadDelegate {
            #[unsafe(method(download:willPerformHTTPRedirection:newRequest:decisionHandler:))]
            unsafe fn download_will_perform_http_redirection(
                &self,
                download: &WKDownload,
                _response: &NSHTTPURLResponse,
                request: &NSURLRequest,
                decision_handler: &DynBlock<dyn Fn(WKDownloadRedirectPolicy)>,
            ) {
                let key = (download as *const WKDownload) as usize;
                let guarded_image_service = match self.ivars().tasks.borrow().get(&key) {
                    Some(
                        DownloadTask::PreviewImage { service, .. }
                        | DownloadTask::ArchiveMedia { service, .. },
                    ) => Some(*service),
                    _ => None,
                };
                if let Some(service) = guarded_image_service {
                    let allowed = request
                        .URL()
                        .and_then(|u| u.absoluteString())
                        .is_some_and(|s| is_allowed_image_preview_url(service, &s.to_string()));
                    let policy = if allowed {
                        WKDownloadRedirectPolicy::Allow
                    } else {
                        WKDownloadRedirectPolicy::Cancel
                    };
                    decision_handler.call((policy,));
                    return;
                }
                decision_handler.call((WKDownloadRedirectPolicy::Allow,));
            }

            #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
            unsafe fn download_decide_destination(
                &self,
                download: &WKDownload,
                response: &NSURLResponse,
                suggested_filename: &NSString,
                completion_handler: &DynBlock<dyn Fn(*mut NSURL)>,
            ) {
                let key = (download as *const WKDownload) as usize;
                let guarded_image_info = match self.ivars().tasks.borrow().get(&key) {
                    Some(
                        DownloadTask::PreviewImage {
                            service, dest_tmp, ..
                        }
                        | DownloadTask::ArchiveMedia {
                            service, dest_tmp, ..
                        },
                    ) => Some((*service, dest_tmp.clone())),
                    _ => None,
                };

                if let Some((service, dest_tmp)) = guarded_image_info {
                    let expected_len = response.expectedContentLength();
                    let size_ok = expected_len <= (MAX_HTTP_IMAGE_BYTES as i64);
                    let url_ok = response
                        .URL()
                        .and_then(|u| u.absoluteString())
                        .is_some_and(|s| is_allowed_image_preview_url(service, &s.to_string()));
                    if !size_ok || !url_ok {
                        completion_handler.call((std::ptr::null_mut(),));
                        return;
                    }
                    if let Some(parent) = dest_tmp.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let path_str = NSString::from_str(&dest_tmp.to_string_lossy());
                    let ns_url = NSURL::fileURLWithPath_isDirectory(&path_str, false);
                    completion_handler.call((Retained::as_ptr(&ns_url) as *mut NSURL,));
                    return;
                }

                let dest = reserve_download_destination(&suggested_filename.to_string());
                let file_label = dest
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("download")
                    .to_string();
                self.ivars().tasks.borrow_mut().insert(
                    key,
                    DownloadTask::UserDownload {
                        label: file_label,
                        dest: dest.clone(),
                    },
                );

                let path_str = NSString::from_str(&dest.display().to_string());
                let ns_url = NSURL::fileURLWithPath_isDirectory(&path_str, false);
                completion_handler.call((Retained::as_ptr(&ns_url) as *mut NSURL,));
            }

            #[unsafe(method(downloadDidFinish:))]
            unsafe fn download_did_finish(&self, download: &WKDownload) {
                let key = (download as *const WKDownload) as usize;
                let task = self.ivars().tasks.borrow_mut().remove(&key);
                match task {
                    Some(DownloadTask::PreviewImage {
                        request_id,
                        service,
                        dest_tmp,
                        title_hint,
                    }) => {
                        (self.ivars().on_preview_complete)(PreviewDownloadResult {
                            request_id,
                            service,
                            temp_path: dest_tmp,
                            title_hint,
                            success: true,
                        });
                    }
                    Some(DownloadTask::ArchiveMedia {
                        job_id,
                        service,
                        dest_tmp,
                    }) => {
                        (self.ivars().on_archive_media_complete)(ArchiveMediaDownloadResult {
                            job_id,
                            service,
                            temp_path: dest_tmp,
                            success: true,
                        });
                    }
                    Some(DownloadTask::UserDownload { label, dest }) => {
                        release_download_destination(&dest);
                        (self.ivars().on_complete)(self.ivars().service, Some(label), true);
                    }
                    None => {
                        (self.ivars().on_complete)(self.ivars().service, None, true);
                    }
                }
            }

            #[unsafe(method(download:didFailWithError:resumeData:))]
            unsafe fn download_did_fail(
                &self,
                download: &WKDownload,
                _error: &NSError,
                _resume_data: Option<&NSData>,
            ) {
                let key = (download as *const WKDownload) as usize;
                let task = self.ivars().tasks.borrow_mut().remove(&key);
                match task {
                    Some(DownloadTask::PreviewImage {
                        request_id,
                        service,
                        dest_tmp,
                        title_hint,
                    }) => {
                        (self.ivars().on_preview_complete)(PreviewDownloadResult {
                            request_id,
                            service,
                            temp_path: dest_tmp,
                            title_hint,
                            success: false,
                        });
                    }
                    Some(DownloadTask::ArchiveMedia {
                        job_id,
                        service,
                        dest_tmp,
                    }) => {
                        (self.ivars().on_archive_media_complete)(ArchiveMediaDownloadResult {
                            job_id,
                            service,
                            temp_path: dest_tmp,
                            success: false,
                        });
                    }
                    Some(DownloadTask::UserDownload { label, dest }) => {
                        release_download_destination(&dest);
                        (self.ivars().on_complete)(self.ivars().service, Some(label), false);
                    }
                    None => {
                        (self.ivars().on_complete)(self.ivars().service, None, false);
                    }
                }
            }
        }
    );

    impl ChatHubDownloadDelegate {
        fn new(
            service: ServiceId,
            on_complete: DownloadCompleteCallback,
            on_preview_complete: PreviewDownloadCompleteCallback,
            on_archive_media_complete: ArchiveMediaDownloadCallback,
            mtm: MainThreadMarker,
        ) -> Retained<Self> {
            let this = mtm
                .alloc::<ChatHubDownloadDelegate>()
                .set_ivars(ChatHubDownloadDelegateIvars {
                    service,
                    on_complete,
                    on_preview_complete,
                    on_archive_media_complete,
                    tasks: RefCell::new(HashMap::new()),
                });
            // SAFETY: `this` is freshly allocated on the main thread with initialized ivars
            // and super-initialized via `NSObject::init`.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct ChatHubNavigationDelegateIvars {
        service: ServiceId,
        inner: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
        on_failure: NavFailureCallback,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = ChatHubNavigationDelegateIvars]
        pub struct ChatHubNavigationDelegate;

        unsafe impl NSObjectProtocol for ChatHubNavigationDelegate {}

        unsafe impl WKNavigationDelegate for ChatHubNavigationDelegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            unsafe fn decide_policy_for_navigation_action(
                &self,
                web_view: &WKWebView,
                navigation_action: &WKNavigationAction,
                decision_handler: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
            ) {
                unsafe {
                    let is_subframe = navigation_action
                        .targetFrame()
                        .is_some_and(|frame| !frame.isMainFrame());
                    if is_subframe {
                        let should_download = navigation_action
                            .respondsToSelector(objc2::sel!(shouldPerformDownload))
                            && navigation_action.shouldPerformDownload();
                        if !should_download {
                            if let Some(url) = navigation_action
                                .request()
                                .URL()
                                .and_then(|u| u.absoluteString())
                            {
                                if is_allowed_subframe_url(self.ivars().service, &url.to_string()) {
                                    decision_handler.call((WKNavigationActionPolicy::Allow,));
                                    return;
                                }
                            }
                        }
                    }

                    self.ivars()
                        .inner
                        .webView_decidePolicyForNavigationAction_decisionHandler(
                            web_view,
                            navigation_action,
                            decision_handler,
                        );
                }
            }

            #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
            unsafe fn decide_policy_for_navigation_response(
                &self,
                web_view: &WKWebView,
                navigation_response: &WKNavigationResponse,
                decision_handler: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
            ) {
                unsafe {
                    self.ivars()
                        .inner
                        .webView_decidePolicyForNavigationResponse_decisionHandler(
                            web_view,
                            navigation_response,
                            decision_handler,
                        );
                }
            }

            #[unsafe(method(webView:didCommitNavigation:))]
            unsafe fn did_commit_navigation(
                &self,
                web_view: &WKWebView,
                navigation: Option<&WKNavigation>,
            ) {
                unsafe {
                    self.ivars()
                        .inner
                        .webView_didCommitNavigation(web_view, navigation);
                }
            }

            #[unsafe(method(webView:didFinishNavigation:))]
            unsafe fn did_finish_navigation(
                &self,
                web_view: &WKWebView,
                navigation: Option<&WKNavigation>,
            ) {
                unsafe {
                    self.ivars()
                        .inner
                        .webView_didFinishNavigation(web_view, navigation);
                }
            }

            #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
            unsafe fn navigation_action_did_become_download(
                &self,
                web_view: &WKWebView,
                navigation_action: &WKNavigationAction,
                download: &WKDownload,
            ) {
                unsafe {
                    self.ivars()
                        .inner
                        .webView_navigationAction_didBecomeDownload(
                            web_view,
                            navigation_action,
                            download,
                        );
                }
            }

            #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
            unsafe fn navigation_response_did_become_download(
                &self,
                web_view: &WKWebView,
                navigation_response: &WKNavigationResponse,
                download: &WKDownload,
            ) {
                unsafe {
                    self.ivars()
                        .inner
                        .webView_navigationResponse_didBecomeDownload(
                            web_view,
                            navigation_response,
                            download,
                        );
                }
            }

            #[unsafe(method(webViewWebContentProcessDidTerminate:))]
            unsafe fn web_content_process_did_terminate(&self, web_view: &WKWebView) {
                unsafe {
                    self.ivars()
                        .inner
                        .webViewWebContentProcessDidTerminate(web_view);
                }
            }

            #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
            unsafe fn did_fail_provisional_navigation(
                &self,
                _web_view: &WKWebView,
                _navigation: Option<&WKNavigation>,
                error: &NSError,
            ) {
                let domain = error.domain().to_string();
                let code = error.code();
                if is_ignorable_navigation_error(&domain, code) {
                    return;
                }
                let description = error.localizedDescription().to_string();
                (self.ivars().on_failure)(self.ivars().service, true, code, description);
            }

            #[unsafe(method(webView:didFailNavigation:withError:))]
            unsafe fn did_fail_navigation(
                &self,
                _web_view: &WKWebView,
                _navigation: Option<&WKNavigation>,
                error: &NSError,
            ) {
                let domain = error.domain().to_string();
                let code = error.code();
                if is_ignorable_navigation_error(&domain, code) {
                    return;
                }
                let description = error.localizedDescription().to_string();
                (self.ivars().on_failure)(self.ivars().service, false, code, description);
            }
        }
    );

    impl ChatHubNavigationDelegate {
        fn new(
            service: ServiceId,
            inner: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
            on_failure: NavFailureCallback,
            mtm: MainThreadMarker,
        ) -> Retained<Self> {
            let this = mtm
                .alloc::<ChatHubNavigationDelegate>()
                .set_ivars(ChatHubNavigationDelegateIvars {
                    service,
                    inner,
                    on_failure,
                });
            unsafe { msg_send![super(this), init] }
        }
    }

    /// Strongly retains weak Objective-C delegates for the entire app lifetime.
    pub struct ServiceWebViewHandles {
        _nav_delegate: Option<Retained<ChatHubNavigationDelegate>>,
        download_delegate: Retained<ChatHubDownloadDelegate>,
    }

    pub fn install_mac_delegates(
        webview: &wry::WebView,
        service: ServiceId,
        on_failure: NavFailureCallback,
        on_download_complete: DownloadCompleteCallback,
        on_preview_download_complete: PreviewDownloadCompleteCallback,
        on_archive_media_complete: ArchiveMediaDownloadCallback,
    ) -> Option<ServiceWebViewHandles> {
        let mtm = MainThreadMarker::new()?;
        let wk = webview.webview();

        // Disable hidden Force-Touch link-preview preloads and accidental two-finger swipe
        // back/forward snapshots to keep heavy chat scrolling crisp and low-memory.
        unsafe {
            wk.setAllowsLinkPreview(false);
            wk.setAllowsBackForwardNavigationGestures(false);
        }

        let nav_delegate = unsafe {
            let original = wk.navigationDelegate();
            if let Some(inner) = original {
                let proxy = ChatHubNavigationDelegate::new(service, inner, on_failure, mtm);
                let proto = ProtocolObject::from_ref(&*proxy);
                wk.setNavigationDelegate(Some(proto));
                Some(proxy)
            } else {
                None
            }
        };

        let download_delegate = ChatHubDownloadDelegate::new(
            service,
            on_download_complete,
            on_preview_download_complete,
            on_archive_media_complete,
            mtm,
        );

        Some(ServiceWebViewHandles {
            _nav_delegate: nav_delegate,
            download_delegate,
        })
    }

    /// Starts an authenticated in-session WKDownload into the isolated preview cache directory
    /// without touching `~/Downloads` or triggering user download tooltips.
    pub fn start_preview_download_url(
        webview: &wry::WebView,
        handles: Option<&ServiceWebViewHandles>,
        request_id: u64,
        service: ServiceId,
        url: &str,
        dest_tmp: std::path::PathBuf,
        title_hint: Option<String>,
    ) -> bool {
        let Some(handles) = handles else {
            return false;
        };
        if !is_allowed_image_preview_url(service, url) {
            return false;
        }
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        let url_str = NSString::from_str(parsed.as_str());
        let Some(ns_url) = NSURL::URLWithString(&url_str) else {
            return false;
        };
        let request = NSURLRequest::requestWithURL(&ns_url);
        let wk = webview.webview();
        let delegate_ref = handles.download_delegate.clone();

        let completion = RcBlock::new(move |download_ptr: NonNull<WKDownload>| {
            // SAFETY: WebKit invokes this completion handler on the main thread with a valid
            // non-null `WKDownload`; we register `PreviewImage` before setting the delegate so
            // redirect and destination callbacks always classify this download accurately.
            unsafe {
                let download = download_ptr.as_ref();
                let key = (download as *const WKDownload) as usize;
                delegate_ref.ivars().tasks.borrow_mut().insert(
                    key,
                    DownloadTask::PreviewImage {
                        request_id,
                        service,
                        dest_tmp: dest_tmp.clone(),
                        title_hint: title_hint.clone(),
                    },
                );
                let proto = ProtocolObject::from_ref(&*delegate_ref);
                download.setDelegate(Some(proto));
            }
        });

        // SAFETY: `request` and `completion` are valid Objective-C objects on the main thread.
        unsafe {
            wk.startDownloadUsingRequest_completionHandler(&request, &completion);
        }
        true
    }

    /// Starts an authenticated background WKDownload into `archive_media/.tmp/`,
    /// completely decoupled from `PreviewImage` (`ImageViewer`) and `~/Downloads`.
    pub fn start_archive_media_download_url(
        webview: &wry::WebView,
        handles: Option<&ServiceWebViewHandles>,
        job_id: u64,
        service: ServiceId,
        url: &str,
        dest_tmp: std::path::PathBuf,
    ) -> bool {
        let Some(handles) = handles else {
            return false;
        };
        if !is_allowed_image_preview_url(service, url) {
            return false;
        }
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        let url_str = NSString::from_str(parsed.as_str());
        let Some(ns_url) = NSURL::URLWithString(&url_str) else {
            return false;
        };
        let request = NSURLRequest::requestWithURL(&ns_url);
        let wk = webview.webview();
        let delegate_ref = handles.download_delegate.clone();

        let completion = RcBlock::new(move |download_ptr: NonNull<WKDownload>| {
            // SAFETY: WebKit invokes this completion handler on the main thread with a valid
            // non-null `WKDownload`; registering `ArchiveMedia` before `setDelegate:` ensures
            // redirect/destination/finish callbacks isolate this job from `PreviewImage` and
            // `UserDownload`.
            unsafe {
                let download = download_ptr.as_ref();
                let key = (download as *const WKDownload) as usize;
                delegate_ref.ivars().tasks.borrow_mut().insert(
                    key,
                    DownloadTask::ArchiveMedia {
                        job_id,
                        service,
                        dest_tmp: dest_tmp.clone(),
                    },
                );
                let proto = ProtocolObject::from_ref(&*delegate_ref);
                download.setDelegate(Some(proto));
            }
        });

        // SAFETY: `request` and `completion` are valid Objective-C objects on the main thread.
        unsafe {
            wk.startDownloadUsingRequest_completionHandler(&request, &completion);
        }
        true
    }

    /// Starts an authenticated in-session WKDownload without navigating the main chat webview away.
    pub fn start_download_url(
        webview: &wry::WebView,
        handles: Option<&ServiceWebViewHandles>,
        url: &str,
    ) -> bool {
        let Some(handles) = handles else {
            return false;
        };
        let wk = webview.webview();
        // Percent-encode Unicode/spaces safely before passing to NSURL::URLWithString.
        let encoded_url = url::Url::parse(url)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| url.to_string());
        let url_str = NSString::from_str(&encoded_url);
        let Some(ns_url) = NSURL::URLWithString(&url_str) else {
            return false;
        };
        let request = NSURLRequest::requestWithURL(&ns_url);
        let delegate_ref = handles.download_delegate.clone();

        let completion = RcBlock::new(move |download_ptr: NonNull<WKDownload>| {
            unsafe {
                let download = download_ptr.as_ref();
                let proto = ProtocolObject::from_ref(&*delegate_ref);
                download.setDelegate(Some(proto));
            }
        });

        unsafe {
            wk.startDownloadUsingRequest_completionHandler(&request, &completion);
        }
        true
    }

    /// Stops active page scripts/sockets, navigates to `about:blank`, clears the service's
    /// website data store, and invokes `on_done` only after WebKit completes deletion.
    pub fn clear_service_data_and_then<F>(
        webview: &wry::WebView,
        service: ServiceId,
        on_done: F,
    ) where
        F: FnOnce() + 'static,
    {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = webview.clear_all_browsing_data();
            on_done();
            return;
        };

        let wk = webview.webview();
        unsafe {
            wk.stopLoading();
        }
        let _ = webview.load_url("about:blank");

        let on_done_cell = Rc::new(RefCell::new(Some(on_done)));

        unsafe {
            let config = wk.configuration();
            let store = config.websiteDataStore();
            let default_store = WKWebsiteDataStore::defaultDataStore(mtm);
            let all_types = WKWebsiteDataStore::allWebsiteDataTypes(mtm);

            // On macOS 14+, each service has an isolated WKWebsiteDataStore via dataStoreForIdentifier.
            // If running on macOS 13 fallback (same pointer as defaultDataStore), only remove records
            // belonging to this service's domains so logging out one service never kicks out the other.
            let is_shared_default =
                Retained::as_ptr(&store) == Retained::as_ptr(&default_store);

            if !is_shared_default {
                let date = NSDate::dateWithTimeIntervalSince1970(0.0);
                let cb_cell = on_done_cell.clone();
                let handler = RcBlock::new(move || {
                    if let Some(cb) = cb_cell.borrow_mut().take() {
                        cb();
                    }
                });
                store.removeDataOfTypes_modifiedSince_completionHandler(
                    &all_types, &date, &handler,
                );
            } else {
                let store_clone = store.clone();
                let types_clone = all_types.clone();
                let cb_cell = on_done_cell.clone();

                let fetch_handler =
                    RcBlock::new(move |records_ptr: NonNull<NSArray<WKWebsiteDataRecord>>| {
                        let records = records_ptr.as_ref();
                        let mut matching: Vec<Retained<WKWebsiteDataRecord>> = Vec::new();
                        let count = records.count();
                        for idx in 0..count {
                            let rec = records.objectAtIndex(idx);
                            let name = rec.displayName().to_string();
                            if service.matches_data_record_domain(&name) {
                                matching.push(rec);
                            }
                        }

                        if matching.is_empty() {
                            if let Some(cb) = cb_cell.borrow_mut().take() {
                                cb();
                            }
                            return;
                        }

                        let filtered = NSArray::from_retained_slice(&matching);
                        let inner_cb = cb_cell.clone();
                        let remove_handler = RcBlock::new(move || {
                            if let Some(cb) = inner_cb.borrow_mut().take() {
                                cb();
                            }
                        });
                        store_clone.removeDataOfTypes_forDataRecords_completionHandler(
                            &types_clone,
                            &filtered,
                            &remove_handler,
                        );
                    });

                store.fetchDataRecordsOfTypes_completionHandler(&all_types, &fetch_handler);
            }
        }
    }

    pub fn is_nsapp_hidden() -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        NSApplication::sharedApplication(mtm).isHidden()
    }

    pub fn unhide_nsapp() {
        if let Some(mtm) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(mtm);
            if app.isHidden() {
                app.unhide(None);
            }
        }
    }

    /// Prevents macOS App Nap from throttling background Messenger/Zalo WebSockets and
    /// heartbeats while still allowing normal Mac system sleep when idle/lid-closed.
    pub struct AppNapGuard {
        token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    }

    impl Drop for AppNapGuard {
        fn drop(&mut self) {
            unsafe {
                NSProcessInfo::processInfo().endActivity(&self.token);
            }
        }
    }

    pub fn prevent_app_nap() -> Option<AppNapGuard> {
        let reason = NSString::from_str("Keep Messenger and Zalo real-time chat connections active");
        let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            &reason,
        );
        Some(AppNapGuard { token })
    }

    /// Retains NSWorkspace system/display wake observers and unregisters both tokens on drop.
    pub struct WakeObserverGuard {
        center: Retained<NSNotificationCenter>,
        system_wake_token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
        screens_wake_token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    }

    impl Drop for WakeObserverGuard {
        fn drop(&mut self) {
            let sys_obj: &AnyObject = self.system_wake_token.as_ref();
            let scr_obj: &AnyObject = self.screens_wake_token.as_ref();
            // SAFETY: Both tokens were returned by `addObserverForName:object:queue:usingBlock:`
            // on `self.center` and are removed exactly once when the guard drops on shutdown.
            unsafe {
                self.center.removeObserver(sys_obj);
                self.center.removeObserver(scr_obj);
            }
        }
    }

    pub fn install_wake_observer<F>(on_wake: F) -> Option<WakeObserverGuard>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let _mtm = MainThreadMarker::new()?;
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let main_queue = NSOperationQueue::mainQueue();

        let cb = Arc::new(on_wake);
        let cb_sys = cb.clone();
        let sys_block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
            cb_sys();
        });
        let scr_block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
            cb();
        });

        // SAFETY: `NSWorkspaceDidWakeNotification` and `NSWorkspaceScreensDidWakeNotification` are
        // AppKit static notification names; passing `None` for sender observes workspace wake events;
        // `cb` is `Arc<F>` (`Send + Sync + 'static`) so both blocks are sound even if Foundation
        // releases an `NSBlockOperation` off the main thread; `main_queue` dispatches callbacks on
        // the main thread; both returned tokens are retained in `WakeObserverGuard` and removed in `Drop`.
        let (system_wake_token, screens_wake_token) = unsafe {
            let sys_token = center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidWakeNotification),
                None,
                Some(&main_queue),
                &sys_block,
            );
            let scr_token = center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceScreensDidWakeNotification),
                None,
                Some(&main_queue),
                &scr_block,
            );
            (sys_token, scr_token)
        };

        Some(WakeObserverGuard {
            center,
            system_wake_token,
            screens_wake_token,
        })
    }

    /// Configures a native macOS Unified Compact toolbar so the 3 traffic lights sit
    /// optically centered inside our 40px unified top bar without fragile frame hacks.
    pub fn configure_unified_titlebar(webview: &wry::WebView) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let ns_window = webview.ns_window();
        let identifier = NSString::from_str("chathub.unified.toolbar");
        let toolbar = NSToolbar::initWithIdentifier(mtm.alloc::<NSToolbar>(), &identifier);
        ns_window.setToolbar(Some(&toolbar));
        ns_window.setToolbarStyle(NSWindowToolbarStyle::UnifiedCompact);
    }
}

#[cfg(not(target_os = "macos"))]
mod fallback {
    use super::{ArchiveMediaDownloadCallback, PreviewDownloadCompleteCallback};
    use crate::service::ServiceId;

    pub type NavFailureCallback = Box<dyn Fn(ServiceId, bool, isize, String) + 'static>;
    pub type DownloadCompleteCallback = Box<dyn Fn(ServiceId, Option<String>, bool) + 'static>;

    pub struct ServiceWebViewHandles;

    pub fn install_mac_delegates(
        _webview: &wry::WebView,
        _service: ServiceId,
        _on_failure: NavFailureCallback,
        _on_download_complete: DownloadCompleteCallback,
        _on_preview_download_complete: PreviewDownloadCompleteCallback,
        _on_archive_media_complete: ArchiveMediaDownloadCallback,
    ) -> Option<ServiceWebViewHandles> {
        None
    }

    pub fn start_download_url(
        _webview: &wry::WebView,
        _handles: Option<&ServiceWebViewHandles>,
        _url: &str,
    ) -> bool {
        false
    }

    pub fn start_preview_download_url(
        _webview: &wry::WebView,
        _handles: Option<&ServiceWebViewHandles>,
        _request_id: u64,
        _service: ServiceId,
        _url: &str,
        _dest_tmp: std::path::PathBuf,
        _title_hint: Option<String>,
    ) -> bool {
        false
    }

    pub fn start_archive_media_download_url(
        _webview: &wry::WebView,
        _handles: Option<&ServiceWebViewHandles>,
        _job_id: u64,
        _service: ServiceId,
        _url: &str,
        _dest_tmp: std::path::PathBuf,
    ) -> bool {
        false
    }

    pub fn clear_service_data_and_then<F>(
        webview: &wry::WebView,
        _service: ServiceId,
        on_done: F,
    ) where
        F: FnOnce() + 'static,
    {
        let _ = webview.clear_all_browsing_data();
        on_done();
    }

    pub fn is_nsapp_hidden() -> bool {
        false
    }

    pub fn unhide_nsapp() {}

    pub struct AppNapGuard;

    pub fn prevent_app_nap() -> Option<AppNapGuard> {
        None
    }

    pub struct WakeObserverGuard;

    pub fn install_wake_observer<F>(_on_wake: F) -> Option<WakeObserverGuard>
    where
        F: Fn() + Send + Sync + 'static,
    {
        None
    }

    pub fn configure_unified_titlebar(_webview: &wry::WebView) {}
}

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(not(target_os = "macos"))]
pub use fallback::*;
