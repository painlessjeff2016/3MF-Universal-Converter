Name:           3mf-universal-converter
Version:        %{app_version}
Release:        1%{?dist}
Summary:        Universal 3MF project converter
License:        MIT
URL:            https://github.com/painlessjeff2016/3MF-Universal-Converter
Source0:        3mf-convert
Source1:        3mf-universal-converter
Source2:        convert-3mf-universal
Source3:        LICENSE
Source4:        universal-icon.png
Source5:        3mf-universal.desktop
Source6:        3mf-universal.py
Source7:        nautilus-helper.py
Suggests:       nautilus-python
Suggests:       zenity
Requires:       libxkbcommon
Requires:       libxkbcommon-x11
Requires:       libglvnd-glx
Requires:       libglvnd-egl
Requires:       mesa-dri-drivers
Recommends:     kdialog
Recommends:     qt6-qttools
Recommends:     unzip
Recommends:     glib2
Recommends:     libnotify
%global debug_package %{nil}

%description
Native Rust desktop and CLI for adapting 3MF projects to a trusted printer
reference, with optional KDE Dolphin integration.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/3mf-convert
install -Dm755 %{SOURCE1} %{buildroot}%{_bindir}/3mf-universal-converter
install -Dm755 %{SOURCE2} %{buildroot}%{_bindir}/convert-3mf-universal
install -Dm644 %{SOURCE3} %{buildroot}%{_licensedir}/%{name}/LICENSE
install -Dm644 %{SOURCE4} %{buildroot}%{_datadir}/pixmaps/%{name}.png
install -Dm755 %{SOURCE5} %{buildroot}%{_datadir}/kio/servicemenus/3mf-universal.desktop
install -Dm755 %{SOURCE5} %{buildroot}%{_datadir}/kservices5/ServiceMenus/3mf-universal.desktop
install -Dm644 %{SOURCE6} %{buildroot}%{_datadir}/nautilus-python/extensions/3mf-universal.py
install -Dm644 %{SOURCE7} %{buildroot}%{_datadir}/3mf-universal-converter/nautilus-helper.py
mkdir -p %{buildroot}%{_datadir}/applications
cat > %{buildroot}%{_datadir}/applications/%{name}.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=3MF Universal Converter
Exec=3mf-universal-converter
Icon=3mf-universal-converter
Terminal=false
Categories=Graphics;Utility;
EOF

%files
%{_datadir}/nautilus-python/extensions/3mf-universal.py
%{_datadir}/3mf-universal-converter/nautilus-helper.py
%license %{_licensedir}/%{name}/LICENSE
%{_bindir}/3mf-convert
%{_bindir}/3mf-universal-converter
%{_bindir}/convert-3mf-universal
%{_datadir}/pixmaps/%{name}.png
%{_datadir}/applications/%{name}.desktop
%{_datadir}/kio/servicemenus/3mf-universal.desktop
%{_datadir}/kservices5/ServiceMenus/3mf-universal.desktop
