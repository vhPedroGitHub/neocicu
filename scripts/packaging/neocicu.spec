Name: neocicu
Version: %{release_version}
Release: 1
Summary: Electronics design and simulation
License: MIT
URL: https://github.com/vhPedroGitHub/neocicu
Requires: libxkbcommon%{?_isa}

%description
Neocicu desktop application, command-line interface, and MCP server.

%install
mkdir -p "%{buildroot}"
cp -a "%{_sourcedir}/payload/." "%{buildroot}/"

%files
%license /usr/share/doc/neocicu/LICENSE
%doc /usr/share/doc/neocicu/README.md
/usr/bin/neocicu
/usr/bin/neocicu-cli
/usr/bin/neocicu-mcp
/usr/share/applications/neocicu.desktop
/usr/share/icons/hicolor/scalable/apps/neocicu.svg
