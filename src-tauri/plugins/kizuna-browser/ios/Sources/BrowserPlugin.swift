// The page Kizuna fetches Cloudflare-protected sites through on iOS (the WKWebView counterpart
// of the desktop app's hidden WebView2 window). The site talks to a real WebKit page with its
// own cookies; when Cloudflare wants a human check, the page is shown as a sheet and the user
// completes it themselves. Nothing here clicks, solves or hides a check.
//
// The page uses the default website data store, so a pass earned here also covers the main UI
// (covers from that site load there too), as on desktop.

import Photos
import SwiftRs
import Tauri
import UIKit
import WebKit

class UrlArgs: Decodable {
  let url: String
}

class JsArgs: Decodable {
  let js: String
}

class CookieArgs: Decodable {
  let url: String
  let name: String
}

class StatusBarArgs: Decodable {
  let hidden: Bool
}

class PathArgs: Decodable {
  let path: String
}

class ShareArgs: Decodable {
  let url: String
  let title: String?
}

class FileArgs: Decodable {
  let path: String
}

/// An in-app web page (see `openPage`). Colours are the app's: background, text, fainter text,
/// accent, as CSS hex.
class WebPageArgs: Decodable {
  let url: String
  let dark: Bool
  let colours: [String]
}

class AppearanceArgs: Decodable {
  /// "light", "dark" or "system"
  let style: String
}

/// The reader hides the status bar while its own bars are hidden (as on Android). iOS asks the
/// root view controller, which Tauri owns, so its class gets a `prefersStatusBarHidden` that
/// reads this flag (installed once, the first time the reader asks).
enum StatusBar {
  static var hidden = false
  private static var installed: Set<String> = []

  static func install(on controller: UIViewController) {
    let cls: AnyClass = type(of: controller)
    let name = NSStringFromClass(cls)
    if installed.contains(name) { return }
    let selector = #selector(getter: UIViewController.prefersStatusBarHidden)
    // On its side an iPhone has no status bar (iOS's own default, which this override replaces).
    let block: @convention(block) (AnyObject) -> Bool = { me in
      StatusBar.hidden || (me as? UIViewController)?.traitCollection.verticalSizeClass == .compact
    }
    let imp = imp_implementationWithBlock(block)
    let types = "B@:"
    if !class_addMethod(cls, selector, imp, types) {
      // The class already overrides it: replace that override.
      class_replaceMethod(cls, selector, imp, types)
    }
    installed.insert(name)
  }
}

/// The sheet's content: hosts the page, reports when the user closes it.
class SheetController: UIViewController, UIAdaptivePresentationControllerDelegate {
  var onUserClose: (() -> Void)?

  @objc func closeTapped() {
    dismiss(animated: true) { [weak self] in self?.onUserClose?() }
  }

  // Swipe-down dismissal.
  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    onUserClose?()
  }
}

extension UIColor {
  /// "#rrggbb" (what the app's theme uses); nil for anything else.
  convenience init?(cssHex: String) {
    let hex = cssHex.trimmingCharacters(in: .whitespaces).dropFirst()
    guard cssHex.trimmingCharacters(in: .whitespaces).hasPrefix("#"), hex.count == 6,
      let n = UInt32(hex, radix: 16)
    else { return nil }
    self.init(
      red: CGFloat((n >> 16) & 0xff) / 255, green: CGFloat((n >> 8) & 0xff) / 255,
      blue: CGFloat(n & 0xff) / 255, alpha: 1)
  }
}

/// Reports once whether the user saved the file or backed out of the "Save to..." picker.
class SavePickerDelegate: NSObject, UIDocumentPickerDelegate {
  private var done: ((Bool) -> Void)?
  init(_ done: @escaping (Bool) -> Void) { self.done = done }

  private func finish(_ saved: Bool) {
    done?(saved)
    done = nil
  }
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    finish(!urls.isEmpty)
  }
  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { finish(false) }
}

/// A title's or chapter's page on its site, inside the app: Close, the site's name, Back, Forward,
/// Reload and Open in Safari. It shares cookies with the page that fetches Cloudflare sites, so a
/// login or a check the user completes here counts there too.
class WebPageController: UIViewController, WKNavigationDelegate, WKUIDelegate {
  private let start: URL
  private let web: WKWebView
  private let progress = UIProgressView(progressViewStyle: .bar)
  private var watching: [NSKeyValueObservation] = []
  private var back: UIBarButtonItem!
  private var forward: UIBarButtonItem!

  init(url: URL, background: UIColor?, accent: UIColor?) {
    start = url
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .default()
    web = WKWebView(frame: .zero, configuration: config)
    super.init(nibName: nil, bundle: nil)
    view.backgroundColor = background ?? .systemBackground
    progress.progressTintColor = accent
  }
  required init?(coder: NSCoder) { fatalError("not used") }

  override func viewDidLoad() {
    super.viewDidLoad()
    web.navigationDelegate = self
    web.uiDelegate = self
    web.allowsBackForwardNavigationGestures = true
    for v in [web, progress] as [UIView] {
      v.translatesAutoresizingMaskIntoConstraints = false
      view.addSubview(v)
    }
    let safe = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      web.topAnchor.constraint(equalTo: safe.topAnchor),
      web.bottomAnchor.constraint(equalTo: safe.bottomAnchor),
      web.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
      web.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
      progress.topAnchor.constraint(equalTo: safe.topAnchor),
      progress.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      progress.trailingAnchor.constraint(equalTo: view.trailingAnchor),
    ])

    navigationItem.leftBarButtonItem = UIBarButtonItem(
      barButtonSystemItem: .close, target: self, action: #selector(closeTapped))
    back = button("chevron.backward", "Back", #selector(backTapped))
    forward = button("chevron.forward", "Forward", #selector(forwardTapped))
    let reload = button("arrow.clockwise", "Reload", #selector(reloadTapped))
    let safari = button("safari", "Open in Safari", #selector(safariTapped))
    let gap = { UIBarButtonItem(barButtonSystemItem: .flexibleSpace, target: nil, action: nil) }
    toolbarItems = [back, gap(), forward, gap(), reload, gap(), safari]

    watching = [
      web.observe(\.estimatedProgress) { [weak self] w, _ in
        self?.progress.progress = Float(w.estimatedProgress)
      },
      web.observe(\.isLoading) { [weak self] w, _ in self?.progress.isHidden = !w.isLoading },
      web.observe(\.canGoBack) { [weak self] _, _ in self?.refresh() },
      web.observe(\.canGoForward) { [weak self] _, _ in self?.refresh() },
      web.observe(\.url) { [weak self] _, _ in self?.refresh() },
    ]
    refresh()
    web.load(URLRequest(url: start))
  }

  private func button(_ symbol: String, _ label: String, _ action: Selector) -> UIBarButtonItem {
    let b = UIBarButtonItem(image: UIImage(systemName: symbol), style: .plain, target: self, action: action)
    b.accessibilityLabel = label
    return b
  }

  private func refresh() {
    back.isEnabled = web.canGoBack
    forward.isEnabled = web.canGoForward
    let host = (web.url ?? start).host ?? ""
    title = host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
  }

  @objc private func closeTapped() { dismiss(animated: true) }
  @objc private func backTapped() { web.goBack() }
  @objc private func forwardTapped() { web.goForward() }
  @objc private func reloadTapped() {
    // After a failed first load there's nothing to reload.
    if web.url == nil { web.load(URLRequest(url: start)) } else { web.reload() }
  }
  @objc private func safariTapped() { UIApplication.shared.open(web.url ?? start) }

  // Web pages only: ads on these sites like to open other apps.
  func webView(
    _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
    decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    let scheme = action.request.url?.scheme?.lowercased() ?? ""
    decisionHandler(["http", "https", "about", "blob", "data"].contains(scheme) ? .allow : .cancel)
  }

  // A link that wants a new window opens here instead.
  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for action: WKNavigationAction, windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    if action.targetFrame == nil, action.navigationType == .linkActivated { webView.load(action.request) }
    return nil
  }

  func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
    // Cancelled: a link was tapped while another page was loading, or an app link was refused.
    let code = (error as NSError).code
    if code == NSURLErrorCancelled || code == 102 { return }
    let alert = UIAlertController(
      title: "Couldn't open the page", message: error.localizedDescription, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "OK", style: .default))
    if presentedViewController == nil { present(alert, animated: true) }
  }

  // iOS stopped the page to free memory: load it again.
  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { reloadTapped() }
}

class BrowserPlugin: Plugin {
  /// Kept while the "Save to..." picker is open (it only holds its delegate weakly).
  private var savePicker: SavePickerDelegate?
  private var page: WKWebView?
  private var sheet: UINavigationController?
  private var closedByUser = false

  /// The app's own web view. With viewport-fit=cover the page lays itself out under the status
  /// bar and home indicator (env(safe-area-inset-*)), so the scroll view mustn't inset it again:
  /// on iOS 17 that left the page short of the screen, the window's splash-pink background
  /// showing below it. Capacitor's default too.
  override func load(webview: WKWebView) {
    webview.scrollView.contentInsetAdjustmentBehavior = .never
    appView = webview
    DispatchQueue.main.async { [self] in
      UIDevice.current.beginGeneratingDeviceOrientationNotifications()
      turning = NotificationCenter.default.addObserver(
        forName: UIDevice.orientationDidChangeNotification, object: nil, queue: .main
      ) { [weak self] _ in
        // Once the turn has settled, and again in case it was a slow one.
        for wait in [0.35, 1.2] {
          DispatchQueue.main.asyncAfter(deadline: .now() + wait) { self?.passSafeArea() }
        }
      }
    }
  }

  private weak var appView: WKWebView?
  private var turning: NSObjectProtocol?

  /// After turning the phone, the page's env(safe-area-inset-*) sometimes kept the upright values:
  /// room for a status bar that's gone, and none beside the camera. So the page gets the window's
  /// real ones (app.css reads them through --safe-*).
  private func passSafeArea() {
    guard let view = appView, let window = view.window else { return }
    let i = window.safeAreaInsets
    let set = [("top", i.top), ("right", i.right), ("bottom", i.bottom), ("left", i.left)]
      .map { "s.setProperty('--safe-\($0.0)','\(Int($0.1.rounded()))px')" }
      .joined(separator: ";")
    view.evaluateJavaScript("(()=>{const s=document.documentElement.style;\(set)})()", completionHandler: nil)
  }

  private func keyWindow() -> UIWindow? {
    let windows = UIApplication.shared.connectedScenes
      .compactMap { $0 as? UIWindowScene }
      .flatMap { $0.windows }
    return windows.first { $0.isKeyWindow } ?? windows.first
  }

  private func topController() -> UIViewController? {
    var top = keyWindow()?.rootViewController
    while let presented = top?.presentedViewController { top = presented }
    return top
  }

  /// Keeps the page in the window (so it keeps loading and running scripts) but behind the app.
  private func park(_ p: WKWebView) {
    guard let w = keyWindow() else { return }
    p.removeFromSuperview()
    p.isUserInteractionEnabled = false
    p.frame = w.bounds
    p.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    w.insertSubview(p, at: 0)
  }

  private func ensurePage() -> WKWebView {
    if let p = page { return p }
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .default()
    // Safari's own "Request Desktop Website", for this page only: source plugins are written
    // against the sites' desktop pages (what Kizuna Desktop's WebView2 gets). Sites that move
    // a desktop browser to another origin (m.webnovel.com -> www) are followed in browser.rs.
    config.defaultWebpagePreferences.preferredContentMode = .desktop
    let p = WKWebView(frame: keyWindow()?.bounds ?? UIScreen.main.bounds, configuration: config)
    page = p
    park(p)
    return p
  }

  private func userClosed() {
    closedByUser = true
    sheet = nil
    if let p = page { park(p) }
  }

  @objc public func navigate(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(UrlArgs.self)
    guard let url = URL(string: args.url) else {
      invoke.reject("bad url \(args.url)")
      return
    }
    DispatchQueue.main.async { [self] in
      ensurePage().load(URLRequest(url: url))
      invoke.resolve()
    }
  }

  @objc public func eval(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(JsArgs.self)
    DispatchQueue.main.async { [self] in
      ensurePage().evaluateJavaScript(args.js) { result, error in
        if let error = error {
          invoke.reject(error.localizedDescription)
        } else if let text = result as? String {
          invoke.resolve(["result": text])
        } else {
          invoke.resolve([String: Any]())
        }
      }
    }
  }

  @objc public func show(_ invoke: Invoke) {
    DispatchQueue.main.async { [self] in
      if sheet != nil {
        invoke.resolve()
        return
      }
      let p = ensurePage()
      closedByUser = false

      let content = SheetController()
      content.title = "Verify you're human"
      content.navigationItem.rightBarButtonItem = UIBarButtonItem(
        barButtonSystemItem: .close, target: content, action: #selector(SheetController.closeTapped))
      content.onUserClose = { [weak self] in self?.userClosed() }

      p.removeFromSuperview()
      p.isUserInteractionEnabled = true
      p.frame = content.view.bounds
      p.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      content.view.addSubview(p)

      let nav = UINavigationController(rootViewController: content)
      nav.presentationController?.delegate = content
      sheet = nav
      topController()?.present(nav, animated: true)
      invoke.resolve()
    }
  }

  @objc public func hide(_ invoke: Invoke) {
    DispatchQueue.main.async { [self] in
      guard let s = sheet else {
        invoke.resolve()
        return
      }
      sheet = nil
      s.dismiss(animated: true) { [weak self] in
        if let p = self?.page { self?.park(p) }
      }
      invoke.resolve()
    }
  }

  @objc public func status(_ invoke: Invoke) {
    DispatchQueue.main.async { [self] in
      invoke.resolve(["open": sheet != nil, "closedByUser": closedByUser])
    }
  }

  @objc public func statusBar(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(StatusBarArgs.self)
    DispatchQueue.main.async { [self] in
      guard let root = keyWindow()?.rootViewController else {
        invoke.resolve()
        return
      }
      StatusBar.install(on: root)
      StatusBar.hidden = args.hidden
      UIView.animate(withDuration: 0.2) { root.setNeedsStatusBarAppearanceUpdate() }
      invoke.resolve()
    }
  }

  /// Keeps a folder (and everything in it) out of iCloud/device backups: downloaded chapters can
  /// be fetched again, and Apple asks apps not to back up re-downloadable data.
  @objc public func excludeFromBackup(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(PathArgs.self)
    var url = URL(fileURLWithPath: args.path, isDirectory: true)
    do {
      try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try url.setResourceValues(values)
      invoke.resolve()
    } catch {
      invoke.reject(error.localizedDescription)
    }
  }

  /// The system share sheet for a link (Messages, copy, AirDrop, ...).
  @objc public func share(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ShareArgs.self)
    DispatchQueue.main.async { [self] in
      guard let url = URL(string: args.url) else {
        invoke.reject("Nothing to share")
        return
      }
      var items: [Any] = [url]
      if let title = args.title, !title.isEmpty { items.insert(title, at: 0) }
      presentShare(items, invoke)
    }
  }

  /// The share sheet for a file in the app's cache (a manga page, the log).
  @objc public func shareFile(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(FileArgs.self)
    DispatchQueue.main.async { [self] in
      guard FileManager.default.fileExists(atPath: args.path) else {
        invoke.reject("Nothing to share")
        return
      }
      presentShare([URL(fileURLWithPath: args.path)], invoke)
    }
  }

  private func presentShare(_ items: [Any], _ invoke: Invoke) {
    guard let top = topController() else {
      invoke.reject("Nothing to share")
      return
    }
    let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
    // iPad shows it as a popover, which needs an anchor (or UIKit throws).
    if let pop = sheet.popoverPresentationController {
      pop.sourceView = top.view
      pop.sourceRect = CGRect(x: top.view.bounds.maxX - 40, y: top.view.safeAreaInsets.top + 24, width: 1, height: 1)
      pop.permittedArrowDirections = [.up]
    }
    top.present(sheet, animated: true)
    invoke.resolve()
  }

  /// Files' "Save to..." picker for a file in the app's cache (backups, the library list).
  /// Answers once the user has saved it (saved: true) or backed out.
  @objc public func saveFile(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(FileArgs.self)
    DispatchQueue.main.async { [self] in
      guard let top = topController() else {
        invoke.reject("Nowhere to show the save dialog")
        return
      }
      let delegate = SavePickerDelegate { [weak self] saved in
        self?.savePicker = nil
        invoke.resolve(["saved": saved])
      }
      savePicker = delegate
      let picker = UIDocumentPickerViewController(
        forExporting: [URL(fileURLWithPath: args.path)], asCopy: true)
      picker.delegate = delegate
      top.present(picker, animated: true)
    }
  }

  /// Adds a picture to Photos. iOS asks once for permission to add (never to read) pictures.
  @objc public func savePicture(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(FileArgs.self)
    PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
      guard status == .authorized || status == .limited else {
        invoke.reject("Allow Kizuna to add photos in Settings > Privacy & Security > Photos")
        return
      }
      // Photos doesn't take every format manga sites use (WebP), so those go in as a decoded picture.
      let file = URL(fileURLWithPath: args.path)
      let native = ["jpg", "jpeg", "png", "gif", "heic"].contains(file.pathExtension.lowercased())
      let image = native ? nil : UIImage(contentsOfFile: args.path)
      if !native && image == nil {
        invoke.reject("Photos can't store this picture")
        return
      }
      PHPhotoLibrary.shared().performChanges({
        if let image = image {
          _ = PHAssetChangeRequest.creationRequestForAsset(from: image)
        } else {
          _ = PHAssetChangeRequest.creationRequestForAssetFromImage(atFileURL: file)
        }
      }) { ok, error in
        if ok {
          invoke.resolve(["saved": true])
        } else {
          invoke.reject(error?.localizedDescription ?? "Photos didn't take the picture")
        }
      }
    }
  }

  /// A title's or chapter's page on its site, inside the app (`WebPageController`).
  @objc public func openPage(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(WebPageArgs.self)
    DispatchQueue.main.async { [self] in
      guard let url = URL(string: args.url), ["http", "https"].contains(url.scheme?.lowercased() ?? "") else {
        invoke.reject("This doesn't have a web page")
        return
      }
      guard let top = topController() else {
        invoke.reject("Nowhere to show the page")
        return
      }
      let colours = args.colours.map { UIColor(cssHex: $0) }
      let background = colours.first ?? nil
      let ink = colours.count > 1 ? colours[1] : nil
      let accent = colours.count > 3 ? colours[3] : nil
      let nav = UINavigationController(
        rootViewController: WebPageController(url: url, background: background, accent: accent))
      nav.modalPresentationStyle = .fullScreen
      nav.overrideUserInterfaceStyle = args.dark ? .dark : .light
      nav.isToolbarHidden = false
      nav.view.tintColor = ink
      let bar = UINavigationBarAppearance()
      bar.configureWithOpaqueBackground()
      let tools = UIToolbarAppearance()
      tools.configureWithOpaqueBackground()
      if let background = background {
        bar.backgroundColor = background
        tools.backgroundColor = background
      }
      if let ink = ink { bar.titleTextAttributes = [.foregroundColor: ink] }
      nav.navigationBar.standardAppearance = bar
      nav.navigationBar.scrollEdgeAppearance = bar
      nav.navigationBar.compactAppearance = bar
      nav.toolbar.standardAppearance = tools
      nav.toolbar.compactAppearance = tools
      if #available(iOS 15.0, *) { nav.toolbar.scrollEdgeAppearance = tools }
      top.present(nav, animated: true)
      invoke.resolve()
    }
  }

  /// The app's Light/Dark choice for native UI: status bar text, the verification sheet, pickers.
  /// "system" follows the phone's own setting.
  @objc public func appearance(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(AppearanceArgs.self)
    DispatchQueue.main.async {
      let style: UIUserInterfaceStyle = args.style == "dark" ? .dark : args.style == "light" ? .light : .unspecified
      for scene in UIApplication.shared.connectedScenes {
        (scene as? UIWindowScene)?.windows.forEach { $0.overrideUserInterfaceStyle = style }
      }
      invoke.resolve()
    }
  }

  @objc public func cookie(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(CookieArgs.self)
    let host = URL(string: args.url)?.host ?? ""
    DispatchQueue.main.async {
      WKWebsiteDataStore.default().httpCookieStore.getAllCookies { cookies in
        let match = cookies.first { c in
          let domain = c.domain.hasPrefix(".") ? String(c.domain.dropFirst()) : c.domain
          return c.name == args.name && (host == domain || host.hasSuffix("." + domain))
        }
        if let m = match {
          invoke.resolve(["value": m.value])
        } else {
          invoke.resolve([String: Any]())
        }
      }
    }
  }
}

@_cdecl("init_plugin_kizuna_browser")
public func initPlugin() -> Plugin {
  return BrowserPlugin()
}

/// Debug builds only (Rust calls this from `breadcrumb`): startup steps drawn on screen, in a
/// window of their own above everything, so a screenshot shows how far the launch got where no
/// log is visible (Appetize's Debug Logs stay empty for this app). Touches pass through, and it
/// goes away a few seconds after the UI has loaded.
final class StartupOverlay {
  static let shared = StartupOverlay()
  private var lines: [String] = []
  private var window: UIWindow?
  private var label: UILabel?
  private var started: Date?
  private var retrying = false

  func add(_ text: String) {
    let start = started ?? Date()
    started = start
    let line = text.count > 90 ? String(text.prefix(87)) + "..." : text
    lines.append(String(format: "%5.1fs ", Date().timeIntervalSince(start)) + line)
    if lines.count > 14 { lines.removeFirst(lines.count - 14) }
    show()
    if text.contains("ui: settings loaded") {
      DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [self] in
        window?.isHidden = true
        window = nil
        label = nil
      }
    }
  }

  private func show() {
    if window == nil {
      guard
        let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
      else {
        // No scene yet (the very first steps run before UIKit has one): try again shortly.
        if !retrying {
          retrying = true
          DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [self] in
            retrying = false
            show()
          }
        }
        return
      }
      let w = UIWindow(windowScene: scene)
      w.windowLevel = .alert + 1
      w.isUserInteractionEnabled = false
      w.backgroundColor = .clear
      let vc = UIViewController()
      vc.view.backgroundColor = .clear
      w.rootViewController = vc
      let l = UILabel()
      l.numberOfLines = 0
      l.font = .monospacedSystemFont(ofSize: 10, weight: .regular)
      l.textColor = .white
      l.backgroundColor = UIColor.black.withAlphaComponent(0.65)
      l.translatesAutoresizingMaskIntoConstraints = false
      vc.view.addSubview(l)
      let guide = vc.view.safeAreaLayoutGuide
      NSLayoutConstraint.activate([
        l.leadingAnchor.constraint(equalTo: guide.leadingAnchor, constant: 8),
        l.trailingAnchor.constraint(equalTo: guide.trailingAnchor, constant: -8),
        l.bottomAnchor.constraint(equalTo: guide.bottomAnchor, constant: -8),
      ])
      w.isHidden = false
      window = w
      label = l
    }
    label?.text = lines.joined(separator: "\n")
  }
}

@_cdecl("kizuna_startup_overlay")
public func startupOverlay(_ message: UnsafePointer<CChar>) {
  let text = String(cString: message)
  DispatchQueue.main.async { StartupOverlay.shared.add(text) }
}
