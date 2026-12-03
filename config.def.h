/* See LICENSE file for copyright and license details. */
static int surfuseragent    = 1;  /* Append Surf version to the user agent */
static char *fulluseragent  = ""; /* Or override the whole user agent string */
/* WebKit leaves out the browser token; many sites need one */
static char *uaappname      = "Version/26.0 Safari/605.1.15";
static char *scriptfile     = "~/.surf/script.js";
static char *styledir       = "~/.surf/styles/";
static char *downloaddir    = "~/Downloads/";

/* Highest priority value will be used.
 * Default parameters are priority 0
 * Per-uri parameters are priority 1
 * Command parameters are priority 2
 */
static Parameter defconfig[ParameterLast] = {
	/* parameter                    Arg value       priority */
	[AccessMicrophone]    =       { { .i = 0 },     },
	[AccessWebcam]        =       { { .i = 0 },     },
	[DarkMode]            =       { { .i = 0 },     },
	[Ephemeral]           =       { { .i = 0 },     },
	[Inspector]           =       { { .i = 0 },     },
	[JavaScript]          =       { { .i = 1 },     },
	[KioskMode]           =       { { .i = 0 },     },
	[LoadImages]          =       { { .i = 1 },     },
	[MediaManualPlay]     =       { { .i = 1 },     },
	[RunInFullscreen]     =       { { .i = 0 },     },
	[ShowIndicators]      =       { { .i = 1 },     },
	[StrictTLS]           =       { { .i = 1 },     },
	[Style]               =       { { .i = 1 },     },
	[ZoomLevel]           =       { { .f = 1.0 },   },
};

static UriParameters uriparams[] = {
	{ "(://|\\.)suckless\\.org(/|$)", {
	  [JavaScript] = { { .i = 0 }, 1 },
	}, },
};

/* default window size: width, height */
static int winsize[] = { 800, 600 };

/* PLUMB(URI) */
/* This is called when some URI which does not begin with "about:",
 * "http://", "https://", "file://", "data:" or "blob:" should be opened.
 */
#define PLUMB(u) {\
        .v = (const char *[]){ "/usr/bin/open", u, NULL } \
}

/* styles */
/*
 * The iteration will stop at the first match, beginning at the beginning of
 * the list.
 */
static SiteSpecific styles[] = {
	/* regexp               file in $styledir */
	{ ".*",                 "default.css" },
};

#define MODKEY NSEventModifierFlagCommand
#define SHIFT  NSEventModifierFlagShift

/* hotkeys */
/*
 * Keys are the characters that the key types without modifiers, in lower
 * case. Cmd-c, Cmd-v, Cmd-x, Cmd-a, Cmd-z, Cmd-w, Cmd-m and Cmd-q are in the
 * menu bar and keep their usual macOS meaning.
 */
static Key keys[] = {
	/* modifier              key             function    arg */
	{ MODKEY,                'g',            prompt,     { .i = PromptGo } },
	{ MODKEY,                'f',            prompt,     { .i = PromptFind } },
	{ MODKEY,                '/',            prompt,     { .i = PromptFind } },

	{ 0,                     KeyEscape,      stop,       { 0 } },
	{ MODKEY,                '.',            stop,       { 0 } },

	{ MODKEY|SHIFT,          'r',            reload,     { .i = 1 } },
	{ MODKEY,                'r',            reload,     { .i = 0 } },

	{ MODKEY,                'l',            navigate,   { .i = +1 } },
	{ MODKEY,                'h',            navigate,   { .i = -1 } },

	/* vertical and horizontal scrolling, in viewport percentage */
	{ MODKEY,                'j',            scrollv,    { .i = +10 } },
	{ MODKEY,                'k',            scrollv,    { .i = -10 } },
	{ MODKEY,                ' ',            scrollv,    { .i = +50 } },
	{ MODKEY,                'b',            scrollv,    { .i = -50 } },
	{ MODKEY,                'i',            scrollh,    { .i = +10 } },
	{ MODKEY,                'u',            scrollh,    { .i = -10 } },

	{ MODKEY|SHIFT,          'j',            zoom,       { .i = -1 } },
	{ MODKEY|SHIFT,          'k',            zoom,       { .i = +1 } },
	{ MODKEY|SHIFT,          'q',            zoom,       { .i = 0  } },
	{ MODKEY,                '-',            zoom,       { .i = -1 } },
	{ MODKEY,                '+',            zoom,       { .i = +1 } },
	{ MODKEY,                '=',            zoom,       { .i = +1 } },
	{ MODKEY,                '0',            zoom,       { .i = 0  } },

	{ MODKEY,                'p',            clipboard,  { .i = 1 } },
	{ MODKEY,                'y',            clipboard,  { .i = 0 } },

	{ MODKEY,                'n',            find,       { .i = +1 } },
	{ MODKEY|SHIFT,          'n',            find,       { .i = -1 } },

	{ MODKEY|SHIFT,          'p',            print,      { 0 } },
	{ MODKEY,                't',            showcert,   { 0 } },

	{ 0,                     KeyF11,         togglefullscreen, { 0 } },
	{ MODKEY|NSEventModifierFlagControl, 'f', togglefullscreen, { 0 } },
	{ MODKEY|SHIFT,          'o',            toggleinspector, { 0 } },

	{ MODKEY|SHIFT,          's',            toggle,     { .i = JavaScript } },
	{ MODKEY|SHIFT,          'i',            toggle,     { .i = LoadImages } },
	{ MODKEY|SHIFT,          't',            toggle,     { .i = StrictTLS } },
	{ MODKEY|SHIFT,          'm',            toggle,     { .i = Style } },
	{ MODKEY|SHIFT,          'd',            toggle,     { .i = DarkMode } },
};

/* button definitions */
/* target can be OnLink (a click that follows a link) or OnAny */
static Button buttons[] = {
	/* target       event mask      button          function        argument */
	{ OnLink,       0,              BtnMiddle,      clicknewwindow, { 0 } },
	{ OnLink,       MODKEY,         BtnMiddle,      clicknewwindow, { 0 } },
	{ OnLink,       MODKEY,         BtnLeft,        clicknewwindow, { 0 } },
	{ OnAny,        0,              BtnBack,        clicknavigate,  { .i = -1 } },
	{ OnAny,        0,              BtnForward,     clicknavigate,  { .i = +1 } },
};
