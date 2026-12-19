# COPR builds the source RPM with `make -f .copr/Makefile srpm outdir=... spec=...` (source type "SCM",
# method "make srpm", started by the webhook on a tag push). It runs in a checkout of the tag, with network,
# so the crates are vendored here (packaging/rpm/make-srpm.sh) and the build itself is offline.
# `spec` is COPR's path to the spec, which make-srpm.sh does not use.
srpm:
	test -n "$(outdir)"
	dnf -y install cargo rust gcc git rpm-build xz
	packaging/rpm/make-srpm.sh HEAD "$(outdir)"
