# surfer - a fast, private, keyboard web browser for macOS
# See LICENSE file for copyright and license details.
#
# usage: make && make install       surfer.app in /Applications
#        sudo make install-cli      the surfer command in /usr/local/bin
#        make dist                  surfer.app.zip, for a GitHub release
#
# Build as your own user: cargo needs your environment (a build as root
# can fail to link, and leaves files that root owns in target/).

PREFIX = /usr/local
APPDIR = /Applications
BIN = target/release/surfer
APP = surfer.app

all: surfer $(APP)

surfer:
	cargo build --release
	cp $(BIN) surfer

surfer.icns: surfer.png
	rm -rf surfer.iconset
	mkdir surfer.iconset
	sips --padToHeightWidth 88 88 surfer.png --out surfer.iconset/pad.png >/dev/null
	sips -z 128 128 surfer.iconset/pad.png \
	    --out surfer.iconset/icon_128x128.png >/dev/null
	sips -z 256 256 surfer.iconset/pad.png \
	    --out surfer.iconset/icon_128x128@2x.png >/dev/null
	rm surfer.iconset/pad.png
	iconutil -c icns -o $@ surfer.iconset
	rm -rf surfer.iconset

$(APP): surfer surfer.icns install.sh
	rm -rf $@
	mkdir -p $@/Contents/MacOS $@/Contents/Resources
	cp surfer $@/Contents/MacOS/surfer
	sed "s/VERSION/$$(cargo pkgid | sed 's/.*[#@]//')/g" < Info.plist \
	    > $@/Contents/Info.plist
	cp surfer.icns $@/Contents/Resources/surfer.icns
	cp install.sh $@/Contents/Resources/install.sh
	codesign --force --sign - $@

app: $(APP)

dist: $(APP)
	rm -f surfer.app.zip
	ditto -c -k --keepParent $(APP) surfer.app.zip

clean:
	cargo clean
	rm -rf surfer surfer.icns surfer.iconset $(APP) surfer.app.zip

install:
	@test -d $(APP) || { echo "make install: run make first, without sudo"; exit 1; }
	rm -rf $(DESTDIR)$(APPDIR)/$(APP)
	cp -R $(APP) $(DESTDIR)$(APPDIR)/$(APP)

install-cli:
	mkdir -p $(DESTDIR)$(PREFIX)/bin
	ln -sf $(APPDIR)/$(APP)/Contents/MacOS/surfer $(DESTDIR)$(PREFIX)/bin/surfer

uninstall:
	rm -rf $(DESTDIR)$(APPDIR)/$(APP)
	rm -f $(DESTDIR)$(PREFIX)/bin/surfer

.PHONY: all surfer app dist clean install install-cli uninstall
