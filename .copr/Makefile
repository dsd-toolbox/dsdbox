# COPR builds the source RPM with `make -f .copr/Makefile srpm outdir=... spec=...` (source type "SCM",
# method "make srpm", started by the webhook on a tag push). It runs in a checkout of the tag, with network,
# so the crates are vendored here (packaging/rpm/make-srpm.sh) and the build itself is offline.
# It stops unless the tag v<packaging/VERSION> points at HEAD, so that no other commit is published under that
# version (COPR's clone has the tags). For a dry run on any commit, call packaging/rpm/make-srpm.sh directly.
# `spec` is COPR's path to the spec, which make-srpm.sh does not use.
srpm:
	test -n "$(outdir)"
	dnf -y install cargo rust gcc git rpm-build xz
	@tag="v$$(git show HEAD:packaging/VERSION | tr -d '[:space:]')"; \
	head=$$(git rev-parse --verify HEAD) || exit 1; \
	tagged=$$(git rev-parse --verify --quiet "refs/tags/$$tag^{commit}") \
	    || { echo "srpm: this checkout has no tag $$tag" >&2; exit 1; }; \
	[ "$$tagged" = "$$head" ] || { echo "srpm: tag $$tag is $$tagged, but HEAD is $$head" >&2; exit 1; }
	packaging/rpm/make-srpm.sh HEAD "$(outdir)"
