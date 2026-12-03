# surf for macOS - simple browser on Cocoa and WKWebView
# See LICENSE file for copyright and license details.
# usage: make [app|install]

VERSION = 2.1

PREFIX = /usr/local
APPDIR = /Applications

CC = clang
MACCFLAGS = -fobjc-arc -mmacosx-version-min=13.3 -Wall -Wno-unused-function \
            -DVERSION=\"$(VERSION)\" $(CFLAGS)
MACLIBS = -framework Cocoa -framework WebKit -framework SecurityInterface

all: surf

config.h:
	cp config.def.h $@

surf.plist: Info.plist
	sed "s/VERSION/$(VERSION)/g" < Info.plist > $@

surf: surf.m config.h arg.h surf.plist
	$(CC) $(MACCFLAGS) $(LDFLAGS) -o $@ surf.m $(MACLIBS) \
	    -Wl,-sectcreate,__TEXT,__info_plist,surf.plist

surf.icns: surf.png
	rm -rf surf.iconset
	mkdir surf.iconset
	sips --padToHeightWidth 88 88 surf.png --out surf.iconset/pad.png >/dev/null
	sips -z 128 128 surf.iconset/pad.png \
	    --out surf.iconset/icon_128x128.png >/dev/null
	sips -z 256 256 surf.iconset/pad.png \
	    --out surf.iconset/icon_128x128@2x.png >/dev/null
	rm surf.iconset/pad.png
	iconutil -c icns -o $@ surf.iconset
	rm -rf surf.iconset

surf.app: surf surf.plist surf.icns
	rm -rf $@
	mkdir -p $@/Contents/MacOS $@/Contents/Resources
	cp surf $@/Contents/MacOS/surf
	cp surf.plist $@/Contents/Info.plist
	cp surf.icns $@/Contents/Resources/surf.icns
	codesign --force --sign - $@

app: surf.app

clean:
	rm -rf surf surf.plist surf.icns surf.iconset surf.app

install: surf surf.app
	mkdir -p $(DESTDIR)$(PREFIX)/bin
	cp -f surf $(DESTDIR)$(PREFIX)/bin
	chmod 755 $(DESTDIR)$(PREFIX)/bin/surf
	rm -rf $(DESTDIR)$(APPDIR)/surf.app
	cp -R surf.app $(DESTDIR)$(APPDIR)/surf.app

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/surf
	rm -rf $(DESTDIR)$(APPDIR)/surf.app

.PHONY: all app clean install uninstall
