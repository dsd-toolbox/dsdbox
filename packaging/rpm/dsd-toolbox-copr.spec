# The COPR package (.copr/Makefile): repackages the release's Linux tarball, built once on GitHub's runner,
# the same files as the release's .rpm (packaging/rpm/dsd-toolbox.spec). COPR builds it without network.
%global debug_package %{nil}
%global __strip /bin/true
%global appid org.dsdtoolbox.DsdToolbox
%global tarname dsd-toolbox-%{upstream}-x86_64-linux

Name:           dsd-toolbox
Version:        %{pkgversion}
Release:        1%{?dist}
Summary:        Measure, convert and upsample DSD audio, extract SACD and PS3 images
License:        GPL-3.0-or-later
URL:            https://github.com/dsd-toolbox/dsd-toolbox-app
Source0:        %{tarname}.tar.gz
ExclusiveArch:  x86_64
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib
Requires:       dsd-toolbox-tui = %{version}-%{release}
Requires:       webkit2gtk4.1
Requires:       gtk3
Requires:       hicolor-icon-theme

%description
DSD Toolbox is one application for working with DSD audio: measure files,
convert between formats, upsample, and extract SACD and PS3 disc images.
This package contains the graphical application.

%package tui
Summary:        Terminal version of DSD Toolbox

%description tui
Terminal version of DSD Toolbox (dsd-toolbox-tui).

%prep
%setup -q -n %{tarname}

%build

%install
install -Dm755 bin/dsd-toolbox-tauri %{buildroot}%{_bindir}/dsd-toolbox-tauri
install -Dm755 bin/dsd-toolbox-tui %{buildroot}%{_bindir}/dsd-toolbox-tui
install -Dm644 share/applications/%{appid}.desktop %{buildroot}%{_datadir}/applications/%{appid}.desktop
mkdir -p %{buildroot}%{_datadir}/icons
cp -r share/icons/hicolor %{buildroot}%{_datadir}/icons/
install -Dm644 share/metainfo/%{appid}.metainfo.xml %{buildroot}%{_metainfodir}/%{appid}.metainfo.xml

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{appid}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{appid}.metainfo.xml

%files
%{_bindir}/dsd-toolbox-tauri
%{_datadir}/applications/%{appid}.desktop
%{_datadir}/icons/hicolor/*/apps/%{appid}.*
%{_metainfodir}/%{appid}.metainfo.xml

%files tui
%{_bindir}/dsd-toolbox-tui

%changelog
* Sat Dec 19 2026 aclater <105859+aclater@users.noreply.github.com> - %{pkgversion}-1
- COPR package from the release tarball
