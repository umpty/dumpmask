IMAGES ?= mysql:8.0 mysql:8.4 mysql:9 mariadb:10.6 mariadb:11.8 mariadb:12

.PHONY: real

test: $(if $(and $(CI),$(filter Linux,$(shell uname))),real)

real:
	set -e; for image in $(IMAGES); do DUMPMASK_IMAGE=$$image cargo test --locked --test real -- --ignored; done
