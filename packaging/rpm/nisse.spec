# The .rpm (Fedora, openSUSE) made from the tarball's programs; nothing is compiled here.
# Built by packaging/rpm/build.sh, which passes the version, packager, homepage and unpacked tarball.
#
# The libraries the programs are linked to are found by rpmbuild itself (by library name, so the same
# package works on Fedora and openSUSE). Added by hand: what nisse-gui loads while running and the tools
# Nisse runs.

%global debug_package %{nil}
%global _build_id_links none
%global _missing_build_ids_terminate_build 0

Name:           nisse
Version:        %{pkg_version}
Release:        1
Summary:        Moves Windows games and saves to Linux
License:        GPL-3.0-or-later
URL:            %{pkg_homepage}
Packager:       %{pkg_packager}
ExclusiveArch:  x86_64

Requires:       libxkbcommon.so.0()(64bit)
Requires:       libEGL.so.1()(64bit)
Requires:       /usr/bin/chattr
Requires:       /usr/bin/lsattr
Requires:       /usr/bin/curl
Recommends:     libwayland-client.so.0()(64bit)
Recommends:     libX11.so.6()(64bit)
Recommends:     udisks2
Recommends:     xdg-utils
Suggests:       python3

%description
Nisse restores Windows game saves from Ludusavi backups into Steam's Proton
folders, copies games from a Windows drive into a Steam library, and prepares
a game's Windows folder without starting the game.

Comes with a desktop app (nisse-gui) and a command line (nisse). python3 is
only needed for umu-launcher, which the app can download.

%install
mkdir -p %{buildroot}%{_prefix}
cp -a %{pkg_tree}/. %{buildroot}%{_prefix}/

%files
%{_bindir}/nisse
%{_bindir}/nisse-gui
%{_datadir}/applications/nisse-gui.desktop
%{_datadir}/icons/hicolor/scalable/apps/nisse-gui.svg
%dir %{_docdir}/nisse
%doc %{_docdir}/nisse/README.md
%license %{_docdir}/nisse/LICENSE
