package com.bibledesk.tv;

import android.app.Activity;
import android.os.Bundle;
import android.webkit.JavascriptInterface;
import android.view.WindowManager;
import android.view.KeyEvent;
import android.webkit.WebSettings;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;

/**
 * One full-screen WebView over the BibleDesk /tv route. It has no navigation
 * of its own: the D-pad drives the page, and Back is a page-owned walk that
 * ends by finishing the app. When the server is unreachable the error page
 * below takes over: OK retries, Back leaves.
 */
public class MainActivity extends Activity {
    private WebView web;
    private boolean showingError = false;
    private int loadGen = 0;

    private static final String ERROR_HTML =
        "<!doctype html><html><head><meta name='viewport' content='width=device-width,initial-scale=1'>"+
        "<style>body{background:#14100b;color:#f5eeda;font-family:sans-serif;display:flex;min-height:100vh;"+
        "margin:0;align-items:center;justify-content:center;text-align:center}"+
        "main{max-width:900px;padding:48px}h1{font-size:64px;margin:0 0 24px}"+
        "p{font-size:32px;line-height:1.5;margin:12px 0}.k{color:#e8a33d;font-weight:bold}</style>"+
        "</head><body><main><h1>Can\u2019t reach BibleDesk</h1>"+
        "<p>Start the BibleDesk server on your computer, then press <span class='k'>OK</span> to try again.</p>"+
        "<p>Press <span class='k'>Back</span> to leave.</p></main></body></html>";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        web = new WebView(this);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true); // /tv remembers where you stopped reading
        web.setWebViewClient(new WebViewClient() {
            @Override
            public void onReceivedError(WebView view, int errorCode, String description, String failingUrl) {
                if (failingUrl == null || !failingUrl.startsWith(BuildConfig.TV_URL)) return; // subresource
                showingError = true;
                view.loadDataWithBaseURL(null, ERROR_HTML, "text/html", "utf-8", null);
            }
            @Override  // API 23+: the system calls this instead of the deprecated form above
            public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
                if (request.isForMainFrame() && request.getUrl() != null
                        && request.getUrl().toString().startsWith(BuildConfig.TV_URL)) {
                    showingError = true;
                    view.loadDataWithBaseURL(null, ERROR_HTML, "text/html", "utf-8", null);
                }
            }
            @Override
            public void onPageFinished(WebView view, String url) {
                if (url != null && url.startsWith("http")) showingError = false;
            }
        });
        web.addJavascriptInterface(new TvShell(), "tvShell");
        setContentView(web);
        loadHome(); // always fresh: restoring a saved error/hung page leaves the keys dead
    }

    /**
     * Loads the reader, with a timeout: a dropped LAN connection can hang the
     * load without ever calling onReceivedError, which would leave a black
     * screen. The generation guard keeps a stale timeout from firing into a
     * newer load.
     */
    private void loadHome() {
        final int g = ++loadGen;
        showingError = false;
        web.loadUrl(BuildConfig.TV_URL);
        web.postDelayed(() -> {
            if (g == loadGen && !showingError && web.getProgress() < 100) {
                showingError = true;
                web.stopLoading();
                web.loadDataWithBaseURL(null, ERROR_HTML, "text/html", "utf-8", null);
            }
        }, 30000);
    }

    /**
     * The page owns the D-pad: this WebView consumes directional keys for its
     * own focus traversal without delivering DOM keydown events, and Center never
     * activates buttons. Every D-pad press is forwarded as a synthetic keydown the
     * reader handles; both flanks are consumed so the WebView neither moves focus
     * nor scrolls behind the page back.
     */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int c = event.getKeyCode();
        if (showingError && web != null) {
            if (event.getAction() == KeyEvent.ACTION_DOWN) {
                if (c == KeyEvent.KEYCODE_DPAD_CENTER) {
                    loadHome(); // fresh load: reloading the data: page would stick
                } else if (c == KeyEvent.KEYCODE_BACK) finish();
            }
            return true;
        }
        String key = null;
        int code = 0;
        if (c == KeyEvent.KEYCODE_DPAD_UP) { key = "ArrowUp"; code = 38; }
        else if (c == KeyEvent.KEYCODE_DPAD_DOWN) { key = "ArrowDown"; code = 40; }
        else if (c == KeyEvent.KEYCODE_DPAD_LEFT) { key = "ArrowLeft"; code = 37; }
        else if (c == KeyEvent.KEYCODE_DPAD_RIGHT) { key = "ArrowRight"; code = 39; }
        else if (c == KeyEvent.KEYCODE_DPAD_CENTER) { key = "Enter"; code = 13; }
        else if (c == KeyEvent.KEYCODE_BACK) { key = "GoBack"; code = 4; }
        if (key == null || web == null) return super.dispatchKeyEvent(event);
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            web.evaluateJavascript(
                "document.dispatchEvent(new KeyboardEvent('keydown',{key:'" + key + "',keyCode:" + code + ",bubbles:true}))",
                null);
        }
        return true;
    }

    @SuppressWarnings("deprecation")
    /** Lets the page finish the app when Back is pressed on the top screen. */
    private class TvShell {
        @JavascriptInterface
        public void exitApp() {
            runOnUiThread(() -> finish());
        }
    }

    @Override
    public void onBackPressed() {
        if (web.canGoBack()) web.goBack();
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        if (web != null) web.destroy();
        super.onDestroy();
    }
}
