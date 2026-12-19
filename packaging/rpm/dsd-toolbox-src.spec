# The COPR package (.copr/Makefile): builds the app from the release's source and its vendored crates, offline,
# with the distribution's Rust: plain cargo, no Rust packaging macros. The files are those of the release's .rpm
# (packaging/rpm/dsd-toolbox.spec). packaging/rpm/make-srpm.sh fills in the version and builds the SRPM.
%global debug_package %{nil}
%global __strip /bin/true
%global appid org.dsdtoolbox.DsdToolbox
%{!?_metainfodir: %global _metainfodir %{_datadir}/metainfo}
# The release's version (0.1.0-beta.1); Version has ~ for - (0.1.0~beta.1).
%global upstream_version @UPSTREAM@

Name:           dsd-toolbox
Version:        @RPMVERSION@
Release:        1%{?dist}
Summary:        Measure, convert and upsample DSD audio, extract SACD and PS3 images
# The app itself; the vendored crates are under their own licences (crates-vendor/*/).
License:        GPL-3.0-or-later
URL:            https://github.com/dsd-toolbox/dsd-toolbox-app
# git archive --prefix=dsd-toolbox-VERSION/ vVERSION
Source0:        %{url}/archive/v%{upstream_version}/%{name}-%{upstream_version}.tar.gz
# cargo vendor --locked --versioned-dirs, of Source0's Cargo.lock
Source1:        %{name}-%{upstream_version}-vendor.tar.xz

# The GUI needs WebKitGTK 4.1, which RHEL 9 and CentOS Stream 9 lack (4.0 on libsoup 2 only) and RHEL 10 and
# CentOS Stream 10 lack (no WebKitGTK). On RHEL and CentOS Stream the package is the terminal app only.
%if 0%{?rhel}
%global with_gui 0
%else
%global with_gui 1
%endif
ExclusiveArch:  x86_64 aarch64
BuildRequires:  cargo >= 1.94
BuildRequires:  rust >= 1.94
BuildRequires:  gcc
%if %{with_gui}
BuildRequires:  pkgconfig(webkit2gtk-4.1)
BuildRequires:  pkgconfig(javascriptcoregtk-4.1)
BuildRequires:  pkgconfig(libsoup-3.0)
BuildRequires:  pkgconfig(gtk+-3.0)
BuildRequires:  pkgconfig(librsvg-2.0)
BuildRequires:  pkgconfig(openssl)
BuildRequires:  desktop-file-utils
%if 0%{?suse_version}
BuildRequires:  appstream-glib
%else
BuildRequires:  libappstream-glib
# openSUSE finds the libraries through the ELF dependencies (libwebkit2gtk-4_1-0, libgtk-3-0).
Requires:       webkit2gtk4.1
Requires:       gtk3
%endif
Requires:       dsd-toolbox-tui = %{version}-%{release}
Requires:       hicolor-icon-theme
%endif

%description
DSD Toolbox is one application for working with DSD audio: measure files,
convert between formats, upsample, and extract SACD and PS3 disc images.
This package contains the graphical application.

%package tui
Summary:        Terminal version of DSD Toolbox

%description tui
Terminal version of DSD Toolbox (dsd-toolbox-tui).

%prep
%autosetup -n %{name}-%{upstream_version}
tar -xJf %{SOURCE1}
mkdir -p .cargo
cat > .cargo/config.toml <<'CFG'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "crates-vendor"

[net]
offline = true
CFG

%build
%if %{with_gui}
cargo build --release --offline --locked -p dsd-toolbox-tauri -p dsd-toolbox-tui
%else
cargo build --release --offline --locked -p dsd-toolbox-tui
%endif

%install
install -Dpm 0755 target/release/dsd-toolbox-tui %{buildroot}%{_bindir}/dsd-toolbox-tui
%if %{with_gui}
install -Dpm 0755 target/release/dsd-toolbox-tauri %{buildroot}%{_bindir}/dsd-toolbox-tauri
install -Dpm 0644 packaging/data/%{appid}.desktop %{buildroot}%{_datadir}/applications/%{appid}.desktop
mkdir -p %{buildroot}%{_datadir}/icons
cp -r packaging/data/icons/hicolor %{buildroot}%{_datadir}/icons/
install -Dpm 0644 packaging/data/%{appid}.metainfo.xml %{buildroot}%{_metainfodir}/%{appid}.metainfo.xml
%endif

%check
%if %{with_gui}
desktop-file-validate %{buildroot}%{_datadir}/applications/%{appid}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{appid}.metainfo.xml
%endif
target/release/dsd-toolbox-tui --version

%if %{with_gui}
%files
%license LICENSE
%{_bindir}/dsd-toolbox-tauri
%{_datadir}/applications/%{appid}.desktop
%{_datadir}/icons/hicolor/*/apps/%{appid}.*
%{_metainfodir}/%{appid}.metainfo.xml
%endif

%files tui
%license LICENSE
%{_bindir}/dsd-toolbox-tui

%changelog
* @DATE@ aclater <105859+aclater@users.noreply.github.com> - @RPMVERSION@-1
- dsd-toolbox @UPSTREAM@ built from source
