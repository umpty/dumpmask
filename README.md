<img src=".github/logo.svg" width="72" height="72" alt="">

# dumpmask

Turns a MySQL or MariaDB dump into one with invented data in which every relation still holds.

Not released yet.

## Install and update

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/umpty/install/main/install.sh | sh -s -- dumpmask
```

Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/umpty/install/main/install.ps1))) -Name dumpmask
```

Run the same command again to update. With Homebrew: `brew install umpty/tap/dumpmask` and `brew upgrade`.

## Usage

```sh
dumpmask
```

## Development

```sh
make check
```

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
