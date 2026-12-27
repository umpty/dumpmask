IMAGES ?= mysql:8.4 mariadb:11.8

.PHONY: real

test: $(if $(and $(CI),$(filter Linux,$(shell uname))),real)

real:
	set -e; for image in $(IMAGES); do DUMPMASK_IMAGE=$$image cargo test --locked --test real -- --ignored; done
