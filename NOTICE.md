# OPEN PLAYER credits

The original OPEN PLAYER sources are under the [MIT license](LICENSE). Third-party software remains under its respective terms. The application includes credits and license texts in Settings → Open-source licences.

## Artwork and layout

The launcher mark comes from the artwork supplied for this project. Movie and series images come from local media.

The on-device series composition code uses the [pico facefinder cascade](https://github.com/nenadmarkus/pico/blob/6ed0feb156a66965b0383fa0e1f5cf2573239567/bench/cascades/facefinder) by Nenad Markus, distributed under the [MIT license](licenses/pico-MIT.txt). The binary is unmodified. It suggests a crop within a still image. No face recognition or biometric profile is created.

React, React DOM and Scheduler are distributed under the MIT license. Their notices are included in the generated application assets. The application uses system fonts. Windows supplies the WebView2 runtime and Android supplies the system WebView.

## Windows

This product uses [MediaInfo](https://mediaarea.net/en/MediaInfo) library, Copyright (c) 2002-2026 MediaArea.net SARL (info@mediaarea.net). The Windows app uses [MediaInfo 26.10](https://mediaarea.net/download/binary/libmediainfo0/26.10/MediaInfo_DLL_26.10_Windows_x64_WithoutInstaller.zip) to read track metadata before playback. See the [library terms](https://mediaarea.net/en/MediaInfo/License).

The portable x64 package contains an unmodified, dynamically loaded LGPL build of libmpv with FFmpeg. The executable stores the library compressed and loads a verified copy from local app storage. Set `OPEN_PLAYER_RUNTIME_DIR` to an absolute folder with a compatible LGPL replacement and MediaInfo.dll to override the bundled libraries. The corresponding [mpv source](https://github.com/mpv-player/mpv/tree/55de5f1627c4a1b308fb08d420a34d09798a34ec), [build configuration](https://github.com/zhongfly/mpv-winbuild/actions/runs/49106942620) and [binary archive](https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-13-55de5f1627/mpv-dev-lgpl-x86_64-20261213-git-55de5f1627.7z) identify the build used for the package. See [mpv copyright](licenses/mpv-Copyright.txt) and the [GNU Lesser General Public License 2.1](licenses/LGPL-2.1.txt). The Windows package script verifies the archive and library digests.

## Android and Android TV

The player uses [AndroidX Media3](https://github.com/androidx/media/tree/8c6678b657ede1e7883fc164ef73ed483c7796c3) and the Gradle wrapper under the [Apache License 2.0](licenses/Apache-2.0.txt). Platform audio and video codecs are supplied by the device.

* On Android 8 and newer both packages use the put.io Media3 decoder 1.11.1+2. See the [upstream attribution](licenses/Android-decoder-NOTICE.txt), [configuration](licenses/Android-decoder-build.txt) and [matching FFmpeg source archive](https://repo1.maven.org/maven2/io/put/media3-ffmpeg-decoder/1.11.1+2/media3-ffmpeg-decoder-1.11.1+2-ffmpeg-source.tar.xz).
* On Android 7 both packages use [matinee-ffmpeg](https://github.com/linusbjorklund/matinee-ffmpeg/tree/52f2b0627c6f8a37ad729620094bc6be28eca8b6) with [FFmpeg 6.0](https://github.com/FFmpeg/FFmpeg/tree/b4a62c32549b8295691a8e0ff2c9b82188923159). See its [configuration](licenses/Android-7-decoder-build.txt).

The bundled audio extension contains FFmpeg libraries under the GNU Lesser General Public License version 2.1 or later. The Android build sources and dependency declarations allow rebuilding the app with a compatible modified extension. Sign such a build with your own key. The app imposes no additional restrictions on modification or debugging of these libraries.

## Shared core

[SQLite](https://sqlite.org/copyright.html) is in the public domain. Rust package versions are recorded in Cargo.lock. See [Rust notices](licenses/Rust.txt) for the licenses of the dependencies, including rusqlite and the Windows bindings.
