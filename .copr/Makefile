# COPR builds the source RPM with `make -f .copr/Makefile srpm outdir=... spec=...` (source type "SCM", method
# "make srpm"). The package repackages the release's Linux tarball (the same binary the .rpm and .deb of the release
# carry), so the SRPM step waits for the tarball of the tag to appear on the GitHub release: the tag push that starts
# COPR is earlier than the release's files. Version: packaging/VERSION (0.1.0-beta.1 gives 0.1.0~beta.1 in RPM).
VERSION := $(shell cat packaging/VERSION)
TARBALL := dsd-toolbox-$(VERSION)-x86_64-linux.tar.gz
URL := https://github.com/dsd-toolbox/dsd-toolbox-app/releases/download/v$(VERSION)/$(TARBALL)

srpm:
	test -n "$(outdir)"
	mkdir -p "$(outdir)/SOURCES" "$(outdir)/SPECS"
	n=0; until curl -fsSL -o "$(outdir)/SOURCES/$(TARBALL)" "$(URL)"; do n=$$((n+1)); [ $$n -le 90 ] || exit 1; sleep 60; done
	cp packaging/rpm/dsd-toolbox-copr.spec "$(outdir)/SPECS/dsd-toolbox.spec"
	rpmbuild -bs "$(outdir)/SPECS/dsd-toolbox.spec" --define "_topdir $(outdir)" --define "dist %{nil}" \
	  --define "upstream $(VERSION)" --define "pkgversion $(subst -,~,$(VERSION))"
	cp "$(outdir)"/SRPMS/*.src.rpm "$(outdir)/"
