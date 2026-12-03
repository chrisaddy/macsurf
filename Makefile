# surf for macOS - simple browser on Cocoa and WKWebView
# See LICENSE file for copyright and license details.
# usage: make [app|install|clean]

PREFIX = /usr/local
APPDIR = /Applications
BIN = target/release/surf

all: surf

surf:
	cargo build --release
	cp $(BIN) surf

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

surf.app: surf surf.icns
	rm -rf $@
	mkdir -p $@/Contents/MacOS $@/Contents/Resources
	cp surf $@/Contents/MacOS/surf
	sed "s/VERSION/$$(cargo pkgid | sed 's/.*[#@]//')/g" < Info.plist \
	    > $@/Contents/Info.plist
	cp surf.icns $@/Contents/Resources/surf.icns
	codesign --force --sign - $@

app: surf.app

clean:
	cargo clean
	rm -rf surf surf.icns surf.iconset surf.app

install: surf surf.app
	mkdir -p $(DESTDIR)$(PREFIX)/bin
	cp -f surf $(DESTDIR)$(PREFIX)/bin
	chmod 755 $(DESTDIR)$(PREFIX)/bin/surf
	rm -rf $(DESTDIR)$(APPDIR)/surf.app
	cp -R surf.app $(DESTDIR)$(APPDIR)/surf.app

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/surf
	rm -rf $(DESTDIR)$(APPDIR)/surf.app

.PHONY: all surf app clean install uninstall
