# Pocketwatch

Tracks signed K-pop polaroids on Mercari Japan and Bunjang.

**Current stage:** the marketplace reading test. The container searches both sites for Jihyo once,
writes what it found to its log, and stops. The tracker, email alerts and web page come next.

## Install on Unraid

1. Open **Docker**, then **Add Container**.
2. Set **Name** to `pocketwatch`.
3. Set **Repository** to `ghcr.io/anotherasian123/pocketwatch:latest`.
4. Select **Apply**, then open the container's **Logs**. The last two lines should say `PASS`.

## Update

Every change to `main` is tested, built and published as `latest`. On the **Docker** page, select
**Check for Updates**, then **apply update** beside `pocketwatch`.

Each build is also tagged with its short commit id. To go back to one, put that id in place of
`latest` in **Repository**.

## Develop

    cargo test
    cargo run --release

The marketplaces are read lightly and for personal use. Bunjang is read only through its Global
site's search pages, because the Korean data feed asks general crawlers to stay away.
