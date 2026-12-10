# Build and install Elcat Studio.
#
#   make                                  # release build
#   sudo make install                     # into /usr/local (udev rule in /etc)
#   make install PREFIX=$HOME/.local INSTALL_UDEV=0
#
# Packagers: make install DESTDIR="$pkgdir" PREFIX=/usr NO_BUILD=1

PREFIX ?= /usr/local
DESTDIR ?=
CARGO ?= cargo
BINDIR := $(PREFIX)/bin
DATADIR := $(PREFIX)/share
ifeq ($(PREFIX),/usr)
UDEVDIR ?= /usr/lib/udev/rules.d
else
UDEVDIR ?= /etc/udev/rules.d
endif
INSTALL_UDEV ?= 1
APP_ID := org.elcatstudio.ElcatStudio
ICON_SIZES := scalable 16x16 24x24 32x32
BINARIES := elcat-studio elgatoctl prompter-host

.PHONY: all build test install uninstall

all: build

build:
	$(CARGO) build --release --locked

test:
	$(CARGO) test --release --locked

install: $(if $(NO_BUILD),,build)
	for bin in $(BINARIES); do install -Dm755 target/release/$$bin "$(DESTDIR)$(BINDIR)/$$bin"; done
	install -Dm644 packaging/linux/$(APP_ID).desktop "$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop"
	for size in $(ICON_SIZES); do install -Dm644 packaging/linux/icons/hicolor/$$size/apps/$(APP_ID).svg "$(DESTDIR)$(DATADIR)/icons/hicolor/$$size/apps/$(APP_ID).svg"; done
ifeq ($(INSTALL_UDEV),1)
	install -Dm644 packaging/linux/70-elcat-studio.rules "$(DESTDIR)$(UDEVDIR)/70-elcat-studio.rules"
endif

uninstall:
	for bin in $(BINARIES); do rm -f "$(DESTDIR)$(BINDIR)/$$bin"; done
	rm -f "$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop"
	for size in $(ICON_SIZES); do rm -f "$(DESTDIR)$(DATADIR)/icons/hicolor/$$size/apps/$(APP_ID).svg"; done
	rm -f "$(DESTDIR)$(UDEVDIR)/70-elcat-studio.rules"
