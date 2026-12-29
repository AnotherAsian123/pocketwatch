# Pocketwatch

Watches Mercari Japan and Bunjang for signed K-pop polaroids, and will advise when to buy. It runs as
one small container on Unraid.

## What works now

This version is a connection test. It searches both marketplaces for Jihyo of TWICE once, writes what
it found to the log, and stops. The last two lines of the log say `PASS` or `FAIL` for each marketplace.

## Coming next

- Emails when a polaroid is listed or its price drops
- Hand-signed and printed signatures told apart, using titles and descriptions
- Japanese and Korean listings shown in English
- A web page to view and correct each polaroid's artist, event and photos
- Buying advice based on past prices

## Install on Unraid

1. Open the Unraid terminal and fetch the template:

   ```
   wget -O /boot/config/plugins/dockerMan/templates-user/my-pocketwatch.xml https://raw.githubusercontent.com/AnotherAsian123/pocketwatch/main/unraid-template.xml
   ```

2. On the **Docker** page, select **Add Container**.
3. Under **Template**, choose **pocketwatch**, then select **Apply**.
4. After about a minute, open the container's **Logs**.

If pocketwatch is already installed, run step 1, then select **Edit** on the container and **Apply**.
Step 1 replaces the saved template, including any settings you changed in it.

## Update

Every change to the app on `main` is tested, built and published as `latest`. On the **Docker** page,
select **Check for Updates**, then **apply update** beside pocketwatch.

Each build is also tagged with its short commit id. To go back to one, put that id in place of `latest`
in **Repository**.

## If a marketplace says FAIL

The lines above the result give the reason. `HTTP 403` means the marketplace refused the connection.
Bunjang does this to some networks, including GitHub's own servers.

## Develop

    cargo test
    cargo run --release

The marketplaces are read lightly and for personal use. Bunjang is read only through its Global site's
search pages, because the Korean data feed asks general crawlers to stay away.
