# Changelog

## 1.0.0 — 2026-12-10

First release.

- `elcat-studio`: GTK 4 app with camera preview, standard and Elgato
  controls, saving and restoring settings, video recording, LED control
  and the Prompter.
- `elgato-devices`: device discovery, UVC extension units, V4L2 and vendor
  controls, product table and per-model layouts; tried with a Facecam 4K.
- `elgatoctl`: command-line tool on top of `elgato-devices`.
- `prompter-host`: runs the Prompter editor and renderer web apps in
  WebKitGTK.
- Packaging: desktop entry, icon, udev rule, Makefile and PKGBUILD.
- Licensed under MIT OR Apache-2.0.
