# Pocketwatch

<img src="icon.png" width="128" alt="The Pocketwatch icon: a signed polaroid in a bowler hat and monocle">

Watches Mercari Japan and Bunjang for signed K-pop polaroids and emails you about new listings and
price drops, with prices in Australian dollars. It runs as one small container on Unraid.

## What works now

- **Follows five groups:** TWICE, Red Velvet, Oh My Girl, WJSN and STAYC.
- **Top priority:** Jihyo, Joy, Hyojung, Seola and Sieun are checked every 15 minutes, with an email
  straight away.
- **Everyone else:** other members are checked every 30 minutes, with one summary email a day.
- **Price drops:** you are told when a price falls at least 3% below the last price you were told.
- **Australian dollars:** each alert estimates the cost with CommBank, PayPal, Wise, Revolut, and ING or
  Up. See [How the Australian dollar prices work](#how-the-australian-dollar-prices-work).
- **Emails for any screen:** they adapt to phones and computers, and to dark mode where the email app
  allows it. Long ones are split so that Gmail does not cut them off.
- **Hand-signed or printed:** each polaroid is marked hand-signed, printed or unclear, and the email
  shows the seller's words that decided it. Printed ones are recorded but not emailed. The mark
  repeats what the seller says; it is not proof.
- **Price check:** each alert says whether the price is good, usual or high for that member, judged
  against past sales. See [How the price check works](#how-the-price-check-works).
- **Sold or taken down:** a polaroid that disappears is looked up to learn whether it sold or was taken
  down, and when. The daily summary lists the ones you had been emailed about, and how soon they went.
- **Price history:** every price seen is kept.
- **English:** Bunjang supplies its own English. Mercari titles and descriptions are translated by your
  own LocalAI server, so nothing is sent to an outside translation service. Alerts are translated
  before they are sent; everything else is translated in quiet moments.

### How the Australian dollar prices work

- No bank or card network offers its purchase rates to programs, CommBank and Mastercard included. Each
  amount is therefore an estimate: the European Central Bank's daily market rate plus the provider's
  published fee. Visa and Mastercard set their own rates, which can differ a little from the market rate.
- The fees, checked on 1 January 2027:

  | Way of paying | Fee used | Worth knowing |
  |---|---|---|
  | CommBank | 3.5% | Some of its cards charge none. Set yours under **CommBank Fee** |
  | PayPal | 4% | When PayPal does the conversion |
  | Wise | 0.63% for yen, 0.84% for won | Fees change often |
  | Revolut | none | 1% at weekends; Standard plan limit of A$2,000 a month |
  | ING or Up | none | ING has monthly conditions |

- Postage and service charges are not included. If the shop converts the price itself, its own rate applies.
  Bunjang's Global site shows prices in US dollars, so check the total at checkout.
- The rates are fetched every six hours and change once each working day. If none newer than ten days can be
  had, prices appear in yen and won only.
- The price check still compares prices in yen or won, so exchange rate movements do not affect it.

### How the price check works

- It compares like with like: hand-signed polaroids of the same member on the same marketplace, sold in
  the past year. Ones showing several members are left out.
- A **good price** is among the cheapest quarter of those sales. **Above the usual price** is among the
  dearest quarter. Everything between is the **usual price**.
- Below 40% of the middle price, it warns you to make sure the polaroid is genuine.
- It needs at least 5 sales to judge. Until then, the alert says how many it has.
- A polaroid taken down has not always sold, so its last asking price is shown separately and never
  counts as a sale.
- Sale prices are the last listed prices. A discount agreed in private cannot be seen.
- New and recently emailed polaroids are looked up within about an hour of disappearing. Older ones can
  take about seven hours, or longer for business sellers on Mercari, whose pages do not show a sale.

## Coming next

- A web page to view and correct each polaroid's artist, event and photos
- Advice on when a sale or price drop is likely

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
| CommBank Fee | 3.5 | Your card's fee on foreign purchases, in percent. Enter `0` if it has none |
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

**Coming from version 0.3:** nothing to do. Your records are kept, and sales already recorded count
towards the price check.

**Coming from version 0.4:** nothing to do. If your CommBank card charges no foreign fee, select **Edit** on
the container, then **Add another Path, Port, Variable, Label or Device**, choose **Variable**, and enter
`COMMBANK_FEE` as the key and `0` as the value.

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
- **Exchange rates:** if the log says they could not be fetched, the last ones are used and it tries again
  every hour.
- **Cannot open the database:** the Data folder must be writable by user `nobody`.

## Develop

    cargo test
    DATA_DIR=. cargo run --release

The artists and the spellings sellers use are in `src/artists.rs`. The words that tell hand-signed
from printed are in `src/judge.rs`. The payment fees are in `src/rates.rs`. To see sample emails, run
`PREVIEW_DIR=/tmp cargo test` and open the pages it saves there. The icon is drawn in `icon.svg`; `icon.png` is the 256-pixel copy that
Unraid shows.

The marketplaces are read lightly and for personal use. Bunjang is read only through its Global site's
pages, because the Korean data feed asks general crawlers to stay away.
