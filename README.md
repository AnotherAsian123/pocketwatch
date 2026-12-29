# Pocketwatch

<img src="icon.png" width="128" alt="The Pocketwatch icon: a signed polaroid in a bowler hat and monocle">

Watches Mercari Japan and Bunjang for signed K-pop polaroids and emails you about new listings and
price drops. It runs as one small container on Unraid.

## What works now

- **Follows five groups:** TWICE, Red Velvet, Oh My Girl, WJSN and STAYC.
- **Top priority:** Jihyo, Joy, Hyojung, Seola and Sieun are checked every 15 minutes, with an email
  straight away.
- **Everyone else:** other members are checked every 30 minutes, with one summary email a day.
- **Price drops:** you are told when a price falls at least 3% below the last price you were told.
- **Hand-signed or printed:** each polaroid is marked hand-signed, printed or unclear, and the email
  shows the seller's words that decided it. Printed ones are recorded but not emailed. The mark
  repeats what the seller says; it is not proof.
- **Price history:** every price and sale seen is kept, ready for the buying advice.
- **English:** Bunjang supplies its own English. Mercari titles and descriptions are translated by your
  own LocalAI server, so nothing is sent to an outside translation service. Alerts are translated
  before they are sent; everything else is translated in quiet moments.

## Coming next

- A web page to view and correct each polaroid's artist, event and photos
- Buying advice based on past prices

## Install on Unraid

1. Open the Unraid terminal and fetch the template:

   ```
   wget -O /boot/config/plugins/dockerMan/templates-user/my-pocketwatch.xml https://raw.githubusercontent.com/AnotherAsian123/pocketwatch/main/unraid-template.xml
   ```

2. On the **Docker** page, select **Add Container**.
3. Under **Template**, choose **pocketwatch**.
4. Fill in the email settings below, then select **Apply**.

A test email arrives within a minute. The first look through both marketplaces can take half an
hour and is recorded without alerts, so that you are not sent every polaroid already on sale.

### Email settings

| Setting | For Gmail |
|---|---|
| Email To | The address that receives the alerts |
| SMTP Host | `smtp.gmail.com` |
| SMTP User | Your full Gmail address |
| SMTP Password | An [app password](https://support.google.com/accounts/answer/185833), not your normal one |

Other providers work too. Their port and security are under **Show more settings**. Without email
settings, alerts appear only in the container's log.

These settings stay on your server. Never put them in this repository.

### Optional settings

| Setting | Default | What it does |
|---|---|---|
| LocalAI URL | `http://192.168.1.10:8080/v1` | The server that translates Mercari listings. Enter `off` to turn translation off |
| LocalAI Model | `Gemma4-12B-QAT-Uncensored-HauhauCS-Balanced-Q4_K_M` | If it is not loaded, the closest one is used |
| LocalAI Key | none | Only if your LocalAI server asks for one |
| Top Priority Minutes | 15 | Time between checks for the top-priority members |
| Other Members Minutes | 30 | Time between checks for everyone else |
| Daily Summary Hour | 8 | When the daily summary is sent, in your server's time zone |

## Update

Every change to the app on `main` is tested, built and published as `latest`. On the **Docker** page,
select **Check for Updates**, then **apply update** beside pocketwatch.

Each build is also tagged with its short commit id. To go back to one, put that id in place of `latest`
in **Repository**.

**Coming from version 0.1:** that version had no settings, so fetch the template again (step 1 above),
then select **Edit** on the container, fill in the email settings and select **Apply**. Fetching the
template later on would clear the settings you have saved.

**Coming from version 0.2:** LocalAI replaces Google Translate, and the defaults above apply without any
change. If your LocalAI address differs, select **Edit** on the container, then **Add another Path, Port,
Variable, Label or Device**, choose **Variable**, and enter `LOCALAI_URL` as the key and your address as
the value. You can remove the Google Translate Key setting.

**Adding the icon to an existing install:** do not fetch the template again. Select **Edit** on the
container, switch on **Advanced View**, paste this into **Icon URL**, then select **Apply**. Your
settings are kept.

```
https://raw.githubusercontent.com/AnotherAsian123/pocketwatch/main/icon.png
```

## If something is wrong

Open the container's **Logs**.

- **Test email failed:** check the SMTP settings. Alerts wait until email works.
- **HTTP 403:** the marketplace refused the connection. Pocketwatch rests for an hour after three
  failures, keeps trying, and emails you if a site stays unreachable for six hours.
- **LocalAI is not answering:** check LocalAI URL. Use the server's network address, not `localhost`.
  Alerts still arrive, in Japanese, and Pocketwatch tries again every 30 minutes.
- **Cannot open the database:** the Data folder must be writable by user `nobody`.

## Develop

    cargo test
    DATA_DIR=. cargo run --release

The artists and the spellings sellers use are in `src/artists.rs`. The words that tell hand-signed
from printed are in `src/judge.rs`. The icon is drawn in `icon.svg`; `icon.png` is the 256-pixel copy that
Unraid shows.

The marketplaces are read lightly and for personal use. Bunjang is read only through its Global site's
pages, because the Korean data feed asks general crawlers to stay away.
