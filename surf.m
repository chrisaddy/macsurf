/* See LICENSE file for copyright and license details.
 *
 * surf for macOS: the same simple browser, on Cocoa and WKWebView.
 * To understand surf, start reading main().
 */
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#import <SecurityInterface/SFCertificatePanel.h>

#include <sys/stat.h>
#include <ctype.h>
#include <limits.h>
#include <regex.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "arg.h"

/* MacTypes.h has a type with the name Style */
#define Style SurfStyle

#define LENGTH(x)       (sizeof(x) / sizeof(x[0]))
#define MODMASK         (NSEventModifierFlagCommand | NSEventModifierFlagShift | \
                         NSEventModifierFlagControl | NSEventModifierFlagOption)

enum { OnLink = 1 << 0, OnAny = 1 << 1 };
enum { BtnLeft = 0, BtnRight = 1, BtnMiddle = 2, BtnBack = 3, BtnForward = 4 };
enum { PromptGo, PromptFind };
enum { KeyEscape = 0x1b, KeyF11 = NSF11FunctionKey };

typedef enum {
	AccessMicrophone,
	AccessWebcam,
	DarkMode,
	Ephemeral,
	Inspector,
	JavaScript,
	KioskMode,
	LoadImages,
	MediaManualPlay,
	RunInFullscreen,
	ShowIndicators,
	StrictTLS,
	Style,
	ZoomLevel,
	ParameterLast
} ParamName;

typedef union {
	int i;
	float f;
	const void *v;
} Arg;

typedef struct {
	Arg val;
	int prio;
} Parameter;

@class Client;

typedef struct {
	NSEventModifierFlags mod;
	unichar key;
	void (*func)(Client *c, const Arg *a);
	const Arg arg;
} Key;

typedef struct {
	unsigned int target;
	NSEventModifierFlags mask;
	int button;
	void (*func)(Client *c, const Arg *a, NSURL *uri);
	const Arg arg;
} Button;

typedef struct {
	const char *uri;
	Parameter config[ParameterLast];
	regex_t re;
} UriParameters;

typedef struct {
	char *regex;
	char *file;
	regex_t re;
} SiteSpecific;

@interface Client : NSObject <WKNavigationDelegate, WKUIDelegate,
                              WKDownloadDelegate, WKScriptMessageHandler,
                              NSWindowDelegate, NSTextFieldDelegate>
{
@public
	Parameter cfg[ParameterLast];
	int mod[ParameterLast];
	int promptmode;
	int tlserr;
	int errorpage;
}
@property (strong) NSWindow *win;
@property (strong) WKWebView *view;
@property (strong) NSTextField *bar;
@property (copy) NSString *overtitle;
@property (copy) NSString *needle;
@property (copy) NSURL *erroruri;
@end

@interface AppDelegate : NSObject <NSApplicationDelegate>
@end

/* Surf */
static void die(const char *errstr, ...);
static void usage(void);
static void setup(void);
static char *untildepath(const char *path);
static Client *newclient(WKWebViewConfiguration *conf);
static Client *clientforwindow(NSWindow *w);
static void loaduri(Client *c, const Arg *a);
static void updatetitle(Client *c);
static void seturiparameters(Client *c, NSURL *uri);
static void setparameter(Client *c, ParamName p);
static void setusercontent(Client *c, NSURL *uri);
static void handleplumb(Client *c, const char *uri);
static void newwindow(Client *c, NSURL *uri);
static void spawn(Client *c, const Arg *a);
static void evalscript(Client *c, const char *fmt, ...);

/* Hotkeys */
static void prompt(Client *c, const Arg *a);
static void reload(Client *c, const Arg *a);
static void print(Client *c, const Arg *a);
static void showcert(Client *c, const Arg *a);
static void clipboard(Client *c, const Arg *a);
static void zoom(Client *c, const Arg *a);
static void scrollv(Client *c, const Arg *a);
static void scrollh(Client *c, const Arg *a);
static void navigate(Client *c, const Arg *a);
static void stop(Client *c, const Arg *a);
static void toggle(Client *c, const Arg *a);
static void togglefullscreen(Client *c, const Arg *a);
static void toggleinspector(Client *c, const Arg *a);
static void find(Client *c, const Arg *a);

/* Buttons */
static void clicknavigate(Client *c, const Arg *a, NSURL *uri);
static void clicknewwindow(Client *c, const Arg *a, NSURL *uri);

static NSMutableArray<Client *> *clients;
static WKContentRuleList *noimages;
static char *stylefile;
char *argv0;
static int launched;

/* configuration, allows nested code to access above variables */
#include "config.h"

/* reports which link the mouse is on, for the title bar */
static NSString *hoverjs =
	@"(function(){var l=null;"
	 "document.addEventListener('mouseover',function(e){"
	 "var a=e.target.closest&&e.target.closest('a[href]');"
	 "var h=a?a.href:'';if(h!==l){l=h;"
	 "window.webkit.messageHandlers.surf.postMessage(h);}},true);"
	 "document.addEventListener('mouseout',function(e){"
	 "if(!e.relatedTarget&&l){l='';"
	 "window.webkit.messageHandlers.surf.postMessage('');}},true);"
	 "})();";

static NSString *noimagesrule =
	@"[{\"trigger\":{\"url-filter\":\".*\",\"resource-type\":[\"image\"]},"
	 "\"action\":{\"type\":\"block\"}}]";

void
die(const char *errstr, ...)
{
	va_list ap;

	va_start(ap, errstr);
	vfprintf(stderr, errstr, ap);
	va_end(ap);
	exit(1);
}

void
usage(void)
{
	die("usage: surf [-dDfFiIkKmMnNsStTv]\n"
	    "[-C stylefile] [-r scriptfile] [-u useragent] [-z zoomlevel] [uri]\n");
}

char *
untildepath(const char *path)
{
	const char *home;
	char *p;

	if (path[0] != '~')
		return strdup(path);
	if (!(home = getenv("HOME")))
		home = NSHomeDirectory().fileSystemRepresentation;
	if (asprintf(&p, "%s%s", home, path + 1) < 0)
		die("surf: asprintf failed\n");
	return p;
}

static NSString *
readfile(const char *path)
{
	char *p = untildepath(path);
	NSString *s = [NSString stringWithContentsOfFile:@(p)
	                       encoding:NSUTF8StringEncoding error:nil];
	free(p);
	return s;
}

static NSString *
jsstring(NSString *s)
{
	NSData *d = [NSJSONSerialization dataWithJSONObject:s ?: @""
	             options:NSJSONWritingFragmentsAllowed error:nil];
	return [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding];
}

void
setup(void)
{
	int i;

	/* spawned programs must not become zombies */
	signal(SIGCHLD, SIG_IGN);

	clients = [NSMutableArray new];

	for (i = 0; i < LENGTH(uriparams); ++i) {
		if (regcomp(&(uriparams[i].re), uriparams[i].uri,
		    REG_EXTENDED)) {
			fprintf(stderr, "Could not compile regex: %s\n",
			        uriparams[i].uri);
			uriparams[i].uri = NULL;
		}
	}
	for (i = 0; i < LENGTH(styles); ++i) {
		if (regcomp(&(styles[i].re), styles[i].regex, REG_EXTENDED)) {
			fprintf(stderr, "Could not compile regex: %s\n",
			        styles[i].regex);
			styles[i].regex = NULL;
		}
	}

	[WKContentRuleListStore.defaultStore
	 compileContentRuleListForIdentifier:@"surf-noimages"
	 encodedContentRuleList:noimagesrule
	 completionHandler:^(WKContentRuleList *l, NSError *e) {
		if (e)
			fprintf(stderr, "surf: image rule: %s\n",
			        e.localizedDescription.UTF8String);
		noimages = l;
		for (Client *c in clients)
			setusercontent(c, c.view.URL);
	}];
}

static void
buildmenu(void)
{
	NSMenu *bar = [NSMenu new], *m;
	NSMenuItem *it;

	it = [bar addItemWithTitle:@"" action:nil keyEquivalent:@""];
	m = [[NSMenu alloc] initWithTitle:@"surf"];
	[m addItemWithTitle:@"Hide surf" action:@selector(hide:)
	      keyEquivalent:@""];
	[m addItem:NSMenuItem.separatorItem];
	[m addItemWithTitle:@"Quit surf" action:@selector(terminate:)
	      keyEquivalent:@"q"];
	it.submenu = m;

	it = [bar addItemWithTitle:@"" action:nil keyEquivalent:@""];
	m = [[NSMenu alloc] initWithTitle:@"Edit"];
	[m addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
	[m addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
	[m addItem:NSMenuItem.separatorItem];
	[m addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
	[m addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
	[m addItemWithTitle:@"Paste" action:@selector(paste:)
	      keyEquivalent:@"v"];
	[m addItemWithTitle:@"Select All" action:@selector(selectAll:)
	      keyEquivalent:@"a"];
	it.submenu = m;

	it = [bar addItemWithTitle:@"" action:nil keyEquivalent:@""];
	m = [[NSMenu alloc] initWithTitle:@"Window"];
	[m addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:)
	      keyEquivalent:@"m"];
	[m addItemWithTitle:@"Close" action:@selector(performClose:)
	      keyEquivalent:@"w"];
	it.submenu = m;
	NSApp.windowsMenu = m;

	NSApp.mainMenu = bar;
}

Client *
clientforwindow(NSWindow *w)
{
	for (Client *c in clients)
		if (c.win == w)
			return c;
	return nil;
}

static Client *
clientforview(WKWebView *v)
{
	for (Client *c in clients)
		if (c.view == v)
			return c;
	return nil;
}

static NSURL *
makeuri(const char *uri)
{
	struct stat st;
	char *apath, *path;
	NSString *s = @(uri);
	NSURL *u;

	if ([s hasPrefix:@"http://"] || [s hasPrefix:@"https://"] ||
	    [s hasPrefix:@"file://"] || [s hasPrefix:@"about:"] ||
	    [s hasPrefix:@"data:"])
		return [NSURL URLWithString:s];

	apath = untildepath(uri);
	if (!stat(apath, &st) && (path = realpath(apath, NULL))) {
		u = [NSURL fileURLWithPath:@(path)];
		free(path);
	} else {
		u = [NSURL URLWithString:[@"https://" stringByAppendingString:s]];
	}
	free(apath);

	return u;
}

void
loaduri(Client *c, const Arg *a)
{
	NSURL *u, *dir;
	BOOL isdir;

	if (!a->v || !*(const char *)a->v)
		return;
	if (!(u = makeuri(a->v))) {
		fprintf(stderr, "surf: invalid uri: %s\n", (const char *)a->v);
		return;
	}

	c->errorpage = 0;
	if ([u isEqual:c.view.URL]) {
		reload(c, a);
	} else if (u.isFileURL) {
		/* allow the page to read its own directory */
		isdir = NO;
		[NSFileManager.defaultManager fileExistsAtPath:u.path
		 isDirectory:&isdir];
		dir = isdir ? u : u.URLByDeletingLastPathComponent;
		[c.view loadFileURL:u allowingReadAccessToURL:dir];
	} else {
		[c.view loadRequest:[NSURLRequest requestWithURL:u]];
	}
	updatetitle(c);
}

void
updatetitle(Client *c)
{
	NSString *name = c.overtitle.length ? c.overtitle :
	                 c->errorpage ? c.erroruri.absoluteString :
	                 c.view.title.length ? c.view.title :
	                 c.view.URL.absoluteString ?: @"";
	char t[8], p;
	int progress;

	if (!c->cfg[ShowIndicators].val.i) {
		c.win.title = name;
		return;
	}

	t[0] = c->cfg[LoadImages].val.i ? 'I' : 'i';
	t[1] = c->cfg[JavaScript].val.i ? 'S' : 's';
	t[2] = c->cfg[Style].val.i      ? 'M' : 'm';
	t[3] = c->cfg[StrictTLS].val.i  ? 'T' : 't';
	t[4] = c->cfg[DarkMode].val.i   ? 'D' : 'd';
	t[5] = '\0';

	if ([c.view.URL.scheme isEqualToString:@"https"])
		p = (c->tlserr || !c.view.hasOnlySecureContent) ? 'U' : 'T';
	else
		p = '-';

	progress = (int)(c.view.estimatedProgress * 100);
	if (c.view.isLoading && progress != 100)
		c.win.title = [NSString stringWithFormat:@"[%i%%] %s:%c | %@",
		               progress, t, p, name];
	else
		c.win.title = [NSString stringWithFormat:@"%s:%c | %@",
		               t, p, name];
}

void
seturiparameters(Client *c, NSURL *uri)
{
	const char *s = uri.absoluteString.UTF8String;
	Parameter *config = NULL;
	int i, p;

	for (i = 0; s && i < LENGTH(uriparams); ++i) {
		if (uriparams[i].uri &&
		    !regexec(&(uriparams[i].re), s, 0, NULL, 0)) {
			config = uriparams[i].config;
			break;
		}
	}

	for (p = 0; p < ParameterLast; ++p) {
		if (c->mod[p])
			continue;
		if (config && config[p].prio > defconfig[p].prio)
			c->cfg[p] = config[p];
		else
			c->cfg[p] = defconfig[p];
	}

	setparameter(c, ZoomLevel);
	setparameter(c, DarkMode);
	setparameter(c, Inspector);
	setusercontent(c, uri);
}

void
setparameter(Client *c, ParamName p)
{
	switch (p) {
	case DarkMode:
		c.view.appearance = [NSAppearance appearanceNamed:
		    c->cfg[DarkMode].val.i ? NSAppearanceNameDarkAqua :
		                             NSAppearanceNameAqua];
		break;
	case Inspector:
		c.view.inspectable = c->cfg[Inspector].val.i;
		break;
	case ZoomLevel:
		c.view.pageZoom = c->cfg[ZoomLevel].val.f;
		break;
	default:
		break;
	}
	updatetitle(c);
}

static NSString *
getstyle(NSURL *uri)
{
	const char *s = uri.absoluteString.UTF8String;
	char *path;
	NSString *css;
	int i;

	if (stylefile)
		return readfile(stylefile);

	for (i = 0; s && i < LENGTH(styles); ++i) {
		if (styles[i].regex &&
		    !regexec(&(styles[i].re), s, 0, NULL, 0)) {
			if (asprintf(&path, "%s%s", styledir, styles[i].file) < 0)
				return nil;
			css = readfile(path);
			free(path);
			return css;
		}
	}
	return nil;
}

/* user scripts apply from the next page load */
void
setusercontent(Client *c, NSURL *uri)
{
	WKUserContentController *uc = c.view.configuration.userContentController;
	NSString *s, *css;

	[uc removeAllUserScripts];
	[uc removeAllContentRuleLists];

	[uc addUserScript:[[WKUserScript alloc] initWithSource:hoverjs
	    injectionTime:WKUserScriptInjectionTimeAtDocumentEnd
	    forMainFrameOnly:YES]];

	if (c->cfg[Style].val.i && (css = getstyle(uri))) {
		s = [NSString stringWithFormat:
		     @"(function(){var s=document.createElement('style');"
		      "s.id='surf-style';s.textContent=%@;"
		      "var a=function(){(document.head||document.documentElement)"
		      ".appendChild(s);};"
		      "if(document.documentElement)a();"
		      "else document.addEventListener('readystatechange',a,"
		      "{once:true});})();", jsstring(css)];
		[uc addUserScript:[[WKUserScript alloc] initWithSource:s
		    injectionTime:WKUserScriptInjectionTimeAtDocumentStart
		    forMainFrameOnly:NO]];
	}

	if ((s = readfile(scriptfile)))
		[uc addUserScript:[[WKUserScript alloc] initWithSource:s
		    injectionTime:WKUserScriptInjectionTimeAtDocumentEnd
		    forMainFrameOnly:YES]];

	if (!c->cfg[LoadImages].val.i && noimages)
		[uc addContentRuleList:noimages];
}

void
evalscript(Client *c, const char *fmt, ...)
{
	va_list ap;
	char *js;

	va_start(ap, fmt);
	if (vasprintf(&js, fmt, ap) < 0)
		js = NULL;
	va_end(ap);
	if (!js)
		return;
	[c.view evaluateJavaScript:@(js) completionHandler:nil];
	free(js);
}

void
handleplumb(Client *c, const char *uri)
{
	Arg a = (Arg)PLUMB(uri);
	spawn(c, &a);
}

void
newwindow(Client *c, NSURL *uri)
{
	Client *n = newclient(nil);
	Arg a = { .v = uri.absoluteString.UTF8String };

	loaduri(n, &a);
}

void
spawn(Client *c, const Arg *a)
{
	if (fork() == 0) {
		setsid();
		execvp(((char **)a->v)[0], (char **)a->v);
		fprintf(stderr, "%s: execvp %s", argv0, ((char **)a->v)[0]);
		perror(" failed");
		_exit(1);
	}
}

static void
showerror(Client *c, NSURL *uri, NSError *e)
{
	NSString *hint = @"", *html;

	if (c->cfg[StrictTLS].val.i &&
	    [e.domain isEqualToString:NSURLErrorDomain] &&
	    e.code <= NSURLErrorSecureConnectionFailed &&
	    e.code >= NSURLErrorClientCertificateRequired)
		hint = @"<p>The certificate is not trusted. "
		        "Press Cmd-Shift-t to turn off strict TLS.</p>";

	html = [NSString stringWithFormat:
	        @"<html><body><p>Could not load %@:</p><p>%@</p>%@</body></html>",
	        [uri.absoluteString stringByReplacingOccurrencesOfString:@"<"
	         withString:@"&lt;"] ?: @"",
	        [e.localizedDescription stringByReplacingOccurrencesOfString:@"<"
	         withString:@"&lt;"], hint];

	c.erroruri = uri;
	[c.view loadHTMLString:html baseURL:nil];
	c->errorpage = 1;
}

Client *
newclient(WKWebViewConfiguration *conf)
{
	Client *c = [Client new];
	NSRect r = NSMakeRect(0, 0, winsize[0], winsize[1]);
	NSView *content;
	int p;

	memcpy(c->cfg, defconfig, sizeof(defconfig));
	memset(c->mod, 0, sizeof(c->mod));

	if (!conf) {
		conf = [WKWebViewConfiguration new];
		conf.websiteDataStore = c->cfg[Ephemeral].val.i ?
		    WKWebsiteDataStore.nonPersistentDataStore :
		    WKWebsiteDataStore.defaultDataStore;
		conf.applicationNameForUserAgent = surfuseragent ?
		    [NSString stringWithFormat:@"%s Surf/" VERSION, uaappname] :
		    @(uaappname);
		conf.mediaTypesRequiringUserActionForPlayback =
		    c->cfg[MediaManualPlay].val.i ?
		    WKAudiovisualMediaTypeAll : WKAudiovisualMediaTypeNone;
		conf.preferences.elementFullscreenEnabled = YES;
	}
	/* each window has its own scripts and styles */
	conf.userContentController = [WKUserContentController new];
	[conf.userContentController addScriptMessageHandler:c name:@"surf"];

	c.win = [[NSWindow alloc] initWithContentRect:r
	         styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
	                   NSWindowStyleMaskMiniaturizable |
	                   NSWindowStyleMaskResizable
	         backing:NSBackingStoreBuffered defer:NO];
	c.win.releasedWhenClosed = NO;
	c.win.delegate = c;
	c.win.collectionBehavior = NSWindowCollectionBehaviorFullScreenPrimary;
	c.win.tabbingMode = NSWindowTabbingModeDisallowed;
	content = c.win.contentView;

	c.view = [[WKWebView alloc] initWithFrame:content.bounds
	          configuration:conf];
	c.view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
	c.view.navigationDelegate = c;
	c.view.UIDelegate = c;
	c.view.allowsBackForwardNavigationGestures = YES;
	c.view.allowsMagnification = YES;
	if (*fulluseragent)
		c.view.customUserAgent = @(fulluseragent);
	[content addSubview:c.view];

	c.bar = [NSTextField textFieldWithString:@""];
	c.bar.frame = NSMakeRect(0, NSHeight(content.bounds) - 22,
	                         NSWidth(content.bounds), 22);
	c.bar.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
	c.bar.font = [NSFont monospacedSystemFontOfSize:13
	              weight:NSFontWeightRegular];
	c.bar.bezeled = NO;
	c.bar.focusRingType = NSFocusRingTypeNone;
	c.bar.delegate = c;
	c.bar.hidden = YES;
	[content addSubview:c.bar];

	for (NSString *k in @[ @"title", @"estimatedProgress", @"URL",
	                       @"loading", @"hasOnlySecureContent" ])
		[c.view addObserver:c forKeyPath:k options:0 context:NULL];

	[clients addObject:c];

	for (p = 0; p < ParameterLast; ++p)
		setparameter(c, p);
	setusercontent(c, nil);

	if (clients.count > 1) {
		r = clients[clients.count - 2].win.frame;
		[c.win setFrameTopLeftPoint:
		 NSMakePoint(NSMinX(r) + 24, NSMaxY(r) - 24)];
	} else {
		[c.win center];
	}
	[c.win makeKeyAndOrderFront:nil];
	[c.win makeFirstResponder:c.view];

	if (c->cfg[RunInFullscreen].val.i || c->cfg[KioskMode].val.i)
		[c.win toggleFullScreen:nil];

	return c;
}

@implementation Client

- (void)observeValueForKeyPath:(NSString *)k ofObject:(id)o
                        change:(NSDictionary *)ch context:(void *)ctx
{
	updatetitle(self);
}

/* WKScriptMessageHandler: the link under the mouse */
- (void)userContentController:(WKUserContentController *)uc
      didReceiveScriptMessage:(WKScriptMessage *)m
{
	if (![m.body isKindOfClass:NSString.class])
		return;
	self.overtitle = m.body;
	updatetitle(self);
}

/* NSWindowDelegate */
- (void)windowWillClose:(NSNotification *)n
{
	for (NSString *k in @[ @"title", @"estimatedProgress", @"URL",
	                       @"loading", @"hasOnlySecureContent" ])
		[self.view removeObserver:self forKeyPath:k];
	[self.view.configuration.userContentController
	 removeScriptMessageHandlerForName:@"surf"];
	[self.view stopLoading];
	self.view.navigationDelegate = nil;
	self.view.UIDelegate = nil;
	[self.view removeFromSuperview];
	self.win.delegate = nil;
	[clients removeObject:self];
}

/* NSTextFieldDelegate: the go and find prompt */
- (BOOL)control:(NSControl *)ctl textView:(NSTextView *)tv
    doCommandBySelector:(SEL)sel
{
	Arg a;

	if (sel == @selector(insertNewline:)) {
		NSString *s = self.bar.stringValue;
		self.bar.hidden = YES;
		[self.win makeFirstResponder:self.view];
		if (promptmode == PromptGo) {
			a.v = s.UTF8String;
			loaduri(self, &a);
		} else {
			self.needle = s;
			a.i = +1;
			find(self, &a);
		}
		return YES;
	}
	if (sel == @selector(cancelOperation:)) {
		self.bar.hidden = YES;
		[self.win makeFirstResponder:self.view];
		return YES;
	}
	return NO;
}

/* WKNavigationDelegate */
- (void)webView:(WKWebView *)v
    decidePolicyForNavigationAction:(WKNavigationAction *)na
    preferences:(WKWebpagePreferences *)prefs
    decisionHandler:(void (^)(WKNavigationActionPolicy,
                              WKWebpagePreferences *))dh
{
	NSURL *u = na.request.URL;
	NSString *scheme = u.scheme.lowercaseString;
	NSEventModifierFlags m = na.modifierFlags & MODMASK;
	int i, btn;

	if (scheme && ![@[ @"http", @"https", @"file", @"about", @"data",
	                   @"blob", @"javascript" ] containsObject:scheme]) {
		handleplumb(self, u.absoluteString.UTF8String);
		dh(WKNavigationActionPolicyCancel, prefs);
		return;
	}

	if (na.navigationType == WKNavigationTypeLinkActivated) {
		/* WebKit gives the button as an index or as a mask */
		btn = (na.buttonNumber == 2 || na.buttonNumber == 4) ?
		      BtnMiddle : BtnLeft;
		for (i = 0; i < LENGTH(buttons); ++i) {
			if ((buttons[i].target & OnLink) &&
			    buttons[i].button == btn && buttons[i].mask == m) {
				buttons[i].func(self, &buttons[i].arg, u);
				dh(WKNavigationActionPolicyCancel, prefs);
				return;
			}
		}
	}

	if (na.targetFrame.isMainFrame && !errorpage) {
		seturiparameters(self, u);
		prefs.allowsContentJavaScript = cfg[JavaScript].val.i;
	}
	dh(WKNavigationActionPolicyAllow, prefs);
}

- (void)webView:(WKWebView *)v
    decidePolicyForNavigationResponse:(WKNavigationResponse *)nr
    decisionHandler:(void (^)(WKNavigationResponsePolicy))dh
{
	if (nr.isForMainFrame && !nr.canShowMIMEType)
		dh(WKNavigationResponsePolicyDownload);
	else
		dh(WKNavigationResponsePolicyAllow);
}

- (void)webView:(WKWebView *)v navigationAction:(WKNavigationAction *)na
    didBecomeDownload:(WKDownload *)d
{
	d.delegate = self;
}

- (void)webView:(WKWebView *)v navigationResponse:(WKNavigationResponse *)nr
    didBecomeDownload:(WKDownload *)d
{
	d.delegate = self;
}

- (void)webView:(WKWebView *)v
    didStartProvisionalNavigation:(WKNavigation *)n
{
	if (!errorpage)
		tlserr = 0;
	self.overtitle = nil;
	updatetitle(self);
}

- (void)webView:(WKWebView *)v didCommitNavigation:(WKNavigation *)n
{
	/* a later page load is no longer the error page */
	if (errorpage && v.URL && ![v.URL.absoluteString
	    isEqualToString:@"about:blank"])
		errorpage = 0;
}

- (void)webView:(WKWebView *)v didFinishNavigation:(WKNavigation *)n
{
	updatetitle(self);
}

- (void)webView:(WKWebView *)v
    didFailProvisionalNavigation:(WKNavigation *)n
    withError:(NSError *)e
{
	NSURL *u = e.userInfo[NSURLErrorFailingURLErrorKey];

	/* cancelled, or the load turned into a download */
	if (([e.domain isEqualToString:NSURLErrorDomain] &&
	     e.code == NSURLErrorCancelled) ||
	    ([e.domain isEqualToString:WKErrorDomain] && e.code == 102) ||
	    [e.domain isEqualToString:@"WebKitErrorDomain"]) {
		updatetitle(self);
		return;
	}
	showerror(self, u, e);
}

- (void)webView:(WKWebView *)v
    didReceiveAuthenticationChallenge:(NSURLAuthenticationChallenge *)ch
    completionHandler:(void (^)(NSURLSessionAuthChallengeDisposition,
                                NSURLCredential *))ch2
{
	SecTrustRef t = ch.protectionSpace.serverTrust;


	if (![ch.protectionSpace.authenticationMethod
	      isEqualToString:NSURLAuthenticationMethodServerTrust] || !t) {
		ch2(NSURLSessionAuthChallengePerformDefaultHandling, nil);
		return;
	}
	if (!SecTrustEvaluateWithError(t, NULL)) {
		tlserr = 1;
		if (!cfg[StrictTLS].val.i) {
			ch2(NSURLSessionAuthChallengeUseCredential,
			    [NSURLCredential credentialForTrust:t]);
			return;
		}
	}
	ch2(NSURLSessionAuthChallengePerformDefaultHandling, nil);
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)v
{
	fprintf(stderr, "web process terminated\n");
	[v reload];
}

/* WKDownloadDelegate */
- (void)download:(WKDownload *)d
    decideDestinationUsingResponse:(NSURLResponse *)r
    suggestedFilename:(NSString *)name
    completionHandler:(void (^)(NSURL *))ch
{
	char *dir = untildepath(downloaddir);
	NSString *base = @(dir), *path, *stem, *ext;
	int i;

	free(dir);
	[NSFileManager.defaultManager createDirectoryAtPath:base
	 withIntermediateDirectories:YES attributes:nil error:nil];

	name = name.lastPathComponent.length ? name.lastPathComponent :
	       @"download";
	stem = name.stringByDeletingPathExtension;
	ext = name.pathExtension;
	path = [base stringByAppendingPathComponent:name];
	for (i = 1; [NSFileManager.defaultManager fileExistsAtPath:path]; ++i)
		path = [base stringByAppendingPathComponent:
		        [NSString stringWithFormat:ext.length ? @"%@-%d.%@" :
		         @"%@-%d", stem, i, ext]];

	fprintf(stderr, "surf: download %s\n", path.UTF8String);
	ch([NSURL fileURLWithPath:path]);
}

- (void)downloadDidFinish:(WKDownload *)d
{
	fprintf(stderr, "surf: download finished\n");
}

- (void)download:(WKDownload *)d didFailWithError:(NSError *)e
    resumeData:(NSData *)rd
{
	fprintf(stderr, "surf: download failed: %s\n",
	        e.localizedDescription.UTF8String);
}

/* WKUIDelegate */
- (WKWebView *)webView:(WKWebView *)v
    createWebViewWithConfiguration:(WKWebViewConfiguration *)conf
    forNavigationAction:(WKNavigationAction *)na
    windowFeatures:(WKWindowFeatures *)wf
{
	return newclient(conf).view;
}

- (void)webViewDidClose:(WKWebView *)v
{
	[self.win close];
}

- (void)webView:(WKWebView *)v
    runJavaScriptAlertPanelWithMessage:(NSString *)msg
    initiatedByFrame:(WKFrameInfo *)f completionHandler:(void (^)(void))ch
{
	NSAlert *a = [NSAlert new];

	a.messageText = msg;
	[a beginSheetModalForWindow:self.win
	 completionHandler:^(NSModalResponse r) { ch(); }];
}

- (void)webView:(WKWebView *)v
    runJavaScriptConfirmPanelWithMessage:(NSString *)msg
    initiatedByFrame:(WKFrameInfo *)f
    completionHandler:(void (^)(BOOL))ch
{
	NSAlert *a = [NSAlert new];

	a.messageText = msg;
	[a addButtonWithTitle:@"OK"];
	[a addButtonWithTitle:@"Cancel"];
	[a beginSheetModalForWindow:self.win
	 completionHandler:^(NSModalResponse r) {
		ch(r == NSAlertFirstButtonReturn);
	}];
}

- (void)webView:(WKWebView *)v
    runJavaScriptTextInputPanelWithPrompt:(NSString *)msg
    defaultText:(NSString *)def initiatedByFrame:(WKFrameInfo *)f
    completionHandler:(void (^)(NSString *))ch
{
	NSAlert *a = [NSAlert new];
	NSTextField *t = [NSTextField textFieldWithString:def ?: @""];

	t.frame = NSMakeRect(0, 0, 300, 24);
	a.messageText = msg;
	a.accessoryView = t;
	[a addButtonWithTitle:@"OK"];
	[a addButtonWithTitle:@"Cancel"];
	[a beginSheetModalForWindow:self.win
	 completionHandler:^(NSModalResponse r) {
		ch(r == NSAlertFirstButtonReturn ? t.stringValue : nil);
	}];
}

- (void)webView:(WKWebView *)v
    runOpenPanelWithParameters:(WKOpenPanelParameters *)p
    initiatedByFrame:(WKFrameInfo *)f
    completionHandler:(void (^)(NSArray<NSURL *> *))ch
{
	NSOpenPanel *o = [NSOpenPanel openPanel];

	o.allowsMultipleSelection = p.allowsMultipleSelection;
	o.canChooseDirectories = p.allowsDirectories;
	[o beginSheetModalForWindow:self.win
	 completionHandler:^(NSModalResponse r) {
		ch(r == NSModalResponseOK ? o.URLs : nil);
	}];
}

- (void)webView:(WKWebView *)v
    requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)o
    initiatedByFrame:(WKFrameInfo *)f type:(WKMediaCaptureType)t
    decisionHandler:(void (^)(WKPermissionDecision))dh
{
	int ok;

	switch (t) {
	case WKMediaCaptureTypeCamera:
		ok = cfg[AccessWebcam].val.i;
		break;
	case WKMediaCaptureTypeMicrophone:
		ok = cfg[AccessMicrophone].val.i;
		break;
	default:
		ok = cfg[AccessWebcam].val.i && cfg[AccessMicrophone].val.i;
		break;
	}
	dh(ok ? WKPermissionDecisionGrant : WKPermissionDecisionDeny);
}

@end

/* Hotkeys */
void
prompt(Client *c, const Arg *a)
{
	c->promptmode = a->i;
	c.bar.placeholderString = a->i == PromptGo ? @"Go:" : @"Find:";
	c.bar.stringValue = a->i == PromptGo ?
	    (c.view.URL.absoluteString ?: @"") : (c.needle ?: @"");
	c.bar.hidden = NO;
	[c.win makeFirstResponder:c.bar];
	[c.bar selectText:nil];
}

void
reload(Client *c, const Arg *a)
{
	Arg u;

	if (c->errorpage && c.erroruri) {
		c->errorpage = 0;
		u.v = c.erroruri.absoluteString.UTF8String;
		[c.view loadRequest:[NSURLRequest requestWithURL:c.erroruri]];
		return;
	}
	if (a->i)
		[c.view reloadFromOrigin];
	else
		[c.view reload];
}

void
print(Client *c, const Arg *a)
{
	NSPrintOperation *op = [c.view printOperationWithPrintInfo:
	                        NSPrintInfo.sharedPrintInfo];

	/* without a frame, WebKit prints empty pages */
	op.view.frame = c.view.bounds;
	[op runOperationModalForWindow:c.win delegate:nil
	 didRunSelector:NULL contextInfo:NULL];
}

void
showcert(Client *c, const Arg *a)
{
	SecTrustRef t = c.view.serverTrust;

	if (!t)
		return;
	[SFCertificatePanel.sharedCertificatePanel
	 beginSheetForWindow:c.win modalDelegate:nil didEndSelector:NULL
	 contextInfo:NULL trust:t showGroup:NO];
}

void
clipboard(Client *c, const Arg *a)
{
	NSPasteboard *pb = NSPasteboard.generalPasteboard;
	NSString *s;
	Arg u;

	if (a->i) { /* load clipboard uri */
		if (!(s = [pb stringForType:NSPasteboardTypeString]))
			return;
		u.v = [s stringByTrimmingCharactersInSet:
		       NSCharacterSet.whitespaceAndNewlineCharacterSet].UTF8String;
		loaduri(c, &u);
	} else { /* copy uri */
		[pb clearContents];
		[pb setString:c.view.URL.absoluteString ?: @""
		      forType:NSPasteboardTypeString];
	}
}

void
zoom(Client *c, const Arg *a)
{
	if (a->i > 0)
		c->cfg[ZoomLevel].val.f = c.view.pageZoom + 0.1;
	else if (a->i < 0)
		c->cfg[ZoomLevel].val.f = c.view.pageZoom - 0.1;
	else
		c->cfg[ZoomLevel].val.f = 1.0;

	c->mod[ZoomLevel] = 1;
	setparameter(c, ZoomLevel);
}

void
scrollv(Client *c, const Arg *a)
{
	evalscript(c, "window.scrollBy(0, %d * (window.innerHeight / 100))",
	           a->i);
}

void
scrollh(Client *c, const Arg *a)
{
	evalscript(c, "window.scrollBy(%d * (window.innerWidth / 100), 0)",
	           a->i);
}

void
navigate(Client *c, const Arg *a)
{
	WKBackForwardListItem *it = [c.view.backForwardList itemAtIndex:a->i];

	if (it)
		[c.view goToBackForwardListItem:it];
}

void
stop(Client *c, const Arg *a)
{
	[c.view stopLoading];
}

void
toggle(Client *c, const Arg *a)
{
	c->cfg[a->i].val.i ^= 1;
	c->mod[a->i] = 1;

	switch (a->i) {
	case JavaScript:
	case LoadImages:
	case Style:
		setusercontent(c, c.view.URL);
		reload(c, &(Arg){ .i = 0 });
		break;
	case StrictTLS:
		reload(c, &(Arg){ .i = 0 });
		break;
	default:
		setparameter(c, a->i);
		break;
	}
	updatetitle(c);
}

void
togglefullscreen(Client *c, const Arg *a)
{
	[c.win toggleFullScreen:nil];
}

void
toggleinspector(Client *c, const Arg *a)
{
	id insp;

	c->cfg[Inspector].val.i = 1;
	c->mod[Inspector] = 1;
	setparameter(c, Inspector);

	/* WebKit has no public call that opens the inspector */
	if ([c.view respondsToSelector:NSSelectorFromString(@"_inspector")] &&
	    (insp = [c.view valueForKey:@"_inspector"])) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Warc-performSelector-leaks"
		if ([[insp valueForKey:@"isVisible"] boolValue])
			[insp performSelector:NSSelectorFromString(@"close")];
		else
			[insp performSelector:NSSelectorFromString(@"show")];
#pragma clang diagnostic pop
	}
}

void
find(Client *c, const Arg *a)
{
	WKFindConfiguration *fc;

	if (!c.needle.length)
		return;

	fc = [WKFindConfiguration new];
	fc.backwards = a->i < 0;
	fc.caseSensitive = NO;
	fc.wraps = YES;
	[c.view findString:c.needle withConfiguration:fc
	 completionHandler:^(WKFindResult *r) {
		if (!r.matchFound) {
			c.overtitle = [NSString stringWithFormat:
			               @"not found: %@", c.needle];
			updatetitle(c);
			c.overtitle = nil;
		}
	}];
}

/* Buttons */
void
clicknavigate(Client *c, const Arg *a, NSURL *uri)
{
	navigate(c, a);
}

void
clicknewwindow(Client *c, const Arg *a, NSURL *uri)
{
	newwindow(c, uri);
}

static NSEvent *
keypress(NSEvent *e)
{
	Client *c = clientforwindow(e.window);
	NSString *s = e.charactersIgnoringModifiers;
	NSEventModifierFlags m = e.modifierFlags & MODMASK, km;
	unichar k;
	int i;

	if (!c || c->cfg[KioskMode].val.i || !s.length)
		return e;
	/* the prompt reads its own keys */
	if (!c.bar.hidden && c.win.firstResponder == c.bar.currentEditor)
		return e;

	k = [s characterAtIndex:0];
	if (k < 128 && isupper(k))
		k = tolower(k);

	for (i = 0; i < LENGTH(keys); ++i) {
		if (keys[i].key != k)
			continue;
		km = keys[i].mod;
		/* shift makes symbols like '+', so it does not count there */
		if (km != m && (k >= 128 || isalpha(k) ||
		    (km & ~NSEventModifierFlagShift) !=
		    (m & ~NSEventModifierFlagShift)))
			continue;
		keys[i].func(c, &(keys[i].arg));
		/* escape also leaves fullscreen and closes dialogs */
		return k == KeyEscape ? e : nil;
	}
	return e;
}

static NSEvent *
buttonpress(NSEvent *e)
{
	Client *c = clientforwindow(e.window);
	NSEventModifierFlags m = e.modifierFlags & MODMASK;
	int i;

	if (!c || c->cfg[KioskMode].val.i)
		return e;
	for (i = 0; i < LENGTH(buttons); ++i) {
		if ((buttons[i].target & OnAny) &&
		    buttons[i].button == e.buttonNumber &&
		    buttons[i].mask == m) {
			buttons[i].func(c, &buttons[i].arg, nil);
			return nil;
		}
	}
	return e;
}

@implementation AppDelegate

- (void)applicationDidFinishLaunching:(NSNotification *)n
{
	launched = 1;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
	[NSApp activateIgnoringOtherApps:YES];
#pragma clang diagnostic pop
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)a
{
	return YES;
}

/* links opened from other programs, when surf is the default browser */
- (void)application:(NSApplication *)app openURLs:(NSArray<NSURL *> *)urls
{
	Client *c;
	Arg a;

	for (NSURL *u in urls) {
		c = clients.firstObject;
		if (!c || clients.count > 1 || (c.view.URL &&
		    ![c.view.URL.absoluteString isEqualToString:@"about:blank"]))
			c = newclient(nil);
		a.v = u.absoluteString.UTF8String;
		loaduri(c, &a);
	}
}

@end

int
main(int argc, char *argv[])
{
	Arg arg;
	Client *c;
	AppDelegate *d;

	memset(&arg, 0, sizeof(arg));

	/* old versions of LaunchServices add a -psn_ argument */
	if (argc > 1 && !strncmp(argv[1], "-psn_", 5)) {
		argv[1] = argv[0];
		argv++;
		argc--;
	}

	/* command line args */
	ARGBEGIN {
	case 'C':
		stylefile = EARGF(usage());
		break;
	case 'd':
		defconfig[DarkMode].val.i = 0;
		defconfig[DarkMode].prio = 2;
		break;
	case 'D':
		defconfig[DarkMode].val.i = 1;
		defconfig[DarkMode].prio = 2;
		break;
	case 'f':
		defconfig[RunInFullscreen].val.i = 0;
		defconfig[RunInFullscreen].prio = 2;
		break;
	case 'F':
		defconfig[RunInFullscreen].val.i = 1;
		defconfig[RunInFullscreen].prio = 2;
		break;
	case 'i':
		defconfig[LoadImages].val.i = 0;
		defconfig[LoadImages].prio = 2;
		break;
	case 'I':
		defconfig[LoadImages].val.i = 1;
		defconfig[LoadImages].prio = 2;
		break;
	case 'k':
		defconfig[KioskMode].val.i = 0;
		defconfig[KioskMode].prio = 2;
		break;
	case 'K':
		defconfig[KioskMode].val.i = 1;
		defconfig[KioskMode].prio = 2;
		break;
	case 'm':
		defconfig[Style].val.i = 0;
		defconfig[Style].prio = 2;
		break;
	case 'M':
		defconfig[Style].val.i = 1;
		defconfig[Style].prio = 2;
		break;
	case 'n':
		defconfig[Inspector].val.i = 0;
		defconfig[Inspector].prio = 2;
		break;
	case 'N':
		defconfig[Inspector].val.i = 1;
		defconfig[Inspector].prio = 2;
		break;
	case 'r':
		scriptfile = EARGF(usage());
		break;
	case 's':
		defconfig[JavaScript].val.i = 0;
		defconfig[JavaScript].prio = 2;
		break;
	case 'S':
		defconfig[JavaScript].val.i = 1;
		defconfig[JavaScript].prio = 2;
		break;
	case 't':
		defconfig[StrictTLS].val.i = 0;
		defconfig[StrictTLS].prio = 2;
		break;
	case 'T':
		defconfig[StrictTLS].val.i = 1;
		defconfig[StrictTLS].prio = 2;
		break;
	case 'u':
		fulluseragent = EARGF(usage());
		break;
	case 'v':
		die("surf-"VERSION", see LICENSE for © details\n");
	case 'z':
		defconfig[ZoomLevel].val.f = strtof(EARGF(usage()), NULL);
		defconfig[ZoomLevel].prio = 2;
		break;
	default:
		usage();
	} ARGEND;
	if (argc > 0)
		arg.v = argv[0];
	else
		arg.v = "about:blank";

	@autoreleasepool {
		[NSApplication sharedApplication];
		NSApp.activationPolicy = NSApplicationActivationPolicyRegular;
		d = [AppDelegate new];
		NSApp.delegate = d;
		buildmenu();

		[NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
		 handler:^NSEvent *(NSEvent *e) { return keypress(e); }];
		[NSEvent addLocalMonitorForEventsMatchingMask:
		 NSEventMaskOtherMouseDown
		 handler:^NSEvent *(NSEvent *e) { return buttonpress(e); }];

		setup();
		c = newclient(nil);
		loaduri(c, &arg);

		[NSApp run];
	}

	return 0;
}
