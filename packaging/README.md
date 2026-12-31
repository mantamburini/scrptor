# Packages

What is needed to make packages of Scrptor. What is decided and what is open is in [docs/packaging.md](../docs/packaging.md).

## Arch Linux (AUR)

`aur/PKGBUILD` builds the version of the tag. To try it, in a copy of the folder:

```bash
makepkg --syncdeps            # about ten minutes, without installing
makepkg --printsrcinfo > .SRCINFO   # after each change to the PKGBUILD
```

For a new version: change `pkgver`, put `pkgrel` back to 1, write the new sum with `updpkgsums` (from `pacman-contrib`) or `makepkg -g`, and generate `.SRCINFO` again. The sum can only be made when the tag is on GitHub: until then it is `SKIP`, which checks nothing and must not be published.

## Flatpak

`flatpak/io.github.mantamburini.Scrptor.yml` is for building and trying the program on one's own computer. It cannot be sent to Flathub: see [docs/packaging.md](../docs/packaging.md#flathub).

There is no network while a Flatpak is built, so every library of `Cargo.lock` must be in a list of sources. The list is long and comes from another file, so it is not in the repository: `cargo-sources.json` is generated with [flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo), again at each change of `Cargo.lock`. From the root of the project, at the tag that is being built:

```bash
curl -LO https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/master/cargo/flatpak-cargo-generator.py
uv run --no-project --with tomlkit --with aiohttp flatpak-cargo-generator.py Cargo.lock -o packaging/flatpak/cargo-sources.json
```

Then, with `flatpak-builder` and the Flathub remote:

```bash
cd packaging/flatpak
flatpak-builder --user --install-deps-from=flathub --install --force-clean build io.github.mantamburini.Scrptor.yml
flatpak run io.github.mantamburini.Scrptor
```

For a new version: change `tag`, add its `commit`, generate the list again, and check that the runtime is still the [latest of GNOME](https://release.gnome.org/calendar/).
