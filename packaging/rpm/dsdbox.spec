# Repackages the prebuilt release binaries in packaging/stage (see packaging/stage.sh).
%global debug_package %{nil}
%global __strip /bin/true
%global appid io.github.dsd_toolbox.dsdbox

Name:           dsdbox
Version:        %{pkgversion}
Release:        1%{?dist}
Summary:        Measure, convert and upsample DSD audio, extract SACD and PS3 images
# BSD-3-Clause: the bundled libFLAC and libogg.
License:        GPL-3.0-or-later AND BSD-3-Clause
URL:            https://github.com/dsd-toolbox/dsdbox
ExclusiveArch:  x86_64 aarch64
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib
Requires:       dsdbox-cli = %{version}-%{release}
Requires:       webkit2gtk4.1
Requires:       gtk3
Requires:       hicolor-icon-theme
# libFLAC and libogg are built into the prebuilt binaries (libflac-sys); their licence texts are in
# third-party-notices.md, which both packages carry.
Provides:       bundled(flac-libs) = 1.5.0
Provides:       bundled(libogg) = 1.3.6

%description
dsdbox is one application for working with DSD audio: measure files,
convert between formats, upsample, and extract SACD and PS3 disc images.
This package contains the graphical application.

%package cli
Summary:        dsdbox command line and terminal app
Provides:       bundled(flac-libs) = 1.5.0
Provides:       bundled(libogg) = 1.3.6

%description cli
The dsdbox command: the terminal app (no arguments) and the commands copy, convert,
upsample, measure, converters, info, isrc-submit and settings, with shell completions and
man pages.

%prep

%build

%install
install -Dm755 %{stagedir}/bin/dsdbox-gui %{buildroot}%{_bindir}/dsdbox-gui
install -Dm755 %{stagedir}/bin/dsdbox %{buildroot}%{_bindir}/dsdbox
mkdir -p %{buildroot}%{_datadir}
cp -r %{stagedir}/share/. %{buildroot}%{_datadir}/
install -Dm644 %{datadir_src}/%{appid}.desktop %{buildroot}%{_datadir}/applications/%{appid}.desktop
mkdir -p %{buildroot}%{_datadir}/icons
cp -r %{datadir_src}/icons/hicolor %{buildroot}%{_datadir}/icons/
install -Dm644 %{datadir_src}/%{appid}.xml %{buildroot}%{_datadir}/mime/packages/%{appid}.xml
install -Dm644 %{datadir_src}/%{appid}.metainfo.xml %{buildroot}%{_metainfodir}/%{appid}.metainfo.xml
install -Dm644 %{stagedir}/third-party-notices.md %{buildroot}%{_defaultlicensedir}/%{name}/third-party-notices.md
install -Dm644 %{stagedir}/third-party-notices.md %{buildroot}%{_defaultlicensedir}/%{name}-cli/third-party-notices.md

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{appid}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{appid}.metainfo.xml

%files
%license %{_defaultlicensedir}/%{name}/
%{_bindir}/dsdbox-gui
%{_datadir}/applications/%{appid}.desktop
%{_datadir}/mime/packages/%{appid}.xml
%{_datadir}/icons/hicolor/*/apps/%{appid}.*
%{_metainfodir}/%{appid}.metainfo.xml

%files cli
%license %{_defaultlicensedir}/%{name}-cli/
%{_bindir}/dsdbox
%{_mandir}/man1/dsdbox*.1*
%{_datadir}/bash-completion/completions/dsdbox
%{_datadir}/zsh/site-functions/_dsdbox
%{_datadir}/fish/vendor_completions.d/dsdbox.fish
%{_datadir}/dsdbox/completions/_dsdbox.ps1

%changelog
* Sat Dec 19 2026 aclater <105859+aclater@users.noreply.github.com> - %{version}-1
- Initial package
