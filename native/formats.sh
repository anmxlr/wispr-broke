#!/usr/bin/env bash
set -euo pipefail
version=$(awk -F'"' '/^version = /{print $2; exit}' native/Cargo.toml)
mkdir packages
case $(uname -m) in
  x86_64) arch=x64; deb=amd64 ;;
  arm64|aarch64) arch=arm64; deb=arm64 ;;
  *) exit 1 ;;
esac
if [[ $(uname) == Darwin ]]; then
  ditto -x -k "wispr-broke-macos-$arch.zip" image
  app="image/Wispr Broke.app"
  codesign --verify --deep --strict "$app"
  lipo "$app/Contents/MacOS/wispr-broke" -verify_arch "$(uname -m)"
  ln -s /Applications image/Applications
  file="packages/wispr-broke-macos-$arch.dmg"
  hdiutil create -volname "Wispr Broke" -srcfolder image -format UDZO "$file"
  hdiutil verify "$file"
  exit
fi
cpu=$(uname -m)
prefix="packages/wispr-broke-linux-$arch"
mkdir -p root/opt root/usr/bin root/usr/share/applications
tar xf "wispr-broke-linux-$arch.tar.gz" -C root/opt
bin=root/opt/wispr-broke
ln -s ../../opt/wispr-broke/wispr-broke root/usr/bin/wispr-broke
icon=usr/share/icons/hicolor/256x256/apps/wispr-broke.png
install -Dm644 icons/png/app-icon-dark-256.png "root/$icon"
cat > root/usr/share/applications/wispr-broke.desktop <<EOF
[Desktop Entry]
Type=Application
Name=Wispr Broke
Exec=wispr-broke
Icon=wispr-broke
Terminal=false
Categories=AudioVideo;Audio;
EOF
for exe in wispr-broke wispr-broke-stt-worker wispr-cleanup; do
  ldd "$bin/$exe"
done
"$bin/wispr-broke-stt-worker" --print-defaults
mkdir -p rpmbuild/SPECS
cat > rpmbuild/SPECS/app.spec <<EOF
%global __os_install_post %{nil}
%global debug_package %{nil}
%global _build_id_links none
Name: wispr-broke
Version: $version
Release: 1
Summary: Offline dictation and text cleanup
License: MIT AND Apache-2.0 AND LicenseRef-LFM
%description
Wispr Broke desktop dictation with local speech and cleanup models.
%install
mkdir -p %{buildroot}
cp -a "$PWD/root/." %{buildroot}/
%files
/opt/wispr-broke
/usr/bin/wispr-broke
/usr/share/applications/wispr-broke.desktop
/$icon
EOF
rpmbuild --define "_topdir $PWD/rpmbuild" -bb rpmbuild/SPECS/app.spec
cp rpmbuild/RPMS/*/*.rpm "$prefix.rpm"
rpm -qpR "$prefix.rpm"
mkdir rpm-test
rpm2cpio "$prefix.rpm" | (cd rpm-test && cpio -idm)
diff -qr root rpm-test
mkdir root/DEBIAN
cat > root/DEBIAN/control <<EOF
Package: wispr-broke
Version: $version
Architecture: $deb
Maintainer: anmxlr <178382083+anmxlr@users.noreply.github.com>
Depends: libc6 (>= 2.39), libstdc++6, libasound2t64, libxdo3, libxkbcommon0, libx11-6, libgl1, libgomp1, libwebkit2gtk-4.1-0, curl, xdg-utils
Description: Offline dictation and text cleanup
EOF
dpkg-deb -Zgzip --root-owner-group --build root "$prefix.deb"
dpkg-deb -x "$prefix.deb" deb-test
diff -qr --exclude DEBIAN root deb-test
cp -a deb-test AppDir
cp root/usr/share/applications/*.desktop AppDir/
cp "root/$icon" AppDir/
ln -s wispr-broke.png AppDir/.DirIcon
cp /usr/share/doc/libxdo3/copyright AppDir/opt/wispr-broke/libxdo-copyright
cp /usr/lib/*-linux-gnu/libxdo.so.3 AppDir/opt/wispr-broke/
cat > AppDir/launch <<'EOF'
#!/bin/sh
dir="$(dirname "$(readlink -f "$0")")/opt/wispr-broke"
export LD_LIBRARY_PATH="$dir:${LD_LIBRARY_PATH:-}"
exec "$dir/wispr-broke" "$@"
EOF
chmod 755 AppDir/launch
ln -sfn launch AppDir/AppRun
if [[ $arch == x64 ]]; then
  hash=617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
else
  hash=9a72a744d221576c9347ec074243acc5c3c7568896b12714e0e82e9f0bf47900
fi
curl -fsSL --retry 3 "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-$cpu" -o runtime
echo "$hash  runtime" | sha256sum -c -
mksquashfs AppDir fs.squashfs -noappend -all-root -no-progress
cat runtime fs.squashfs > "$prefix.AppImage"
chmod +x "$prefix.AppImage"
"$prefix.AppImage" --appimage-extract > /dev/null
diff -qr AppDir squashfs-root
