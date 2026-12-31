# x402 facilitator for Shibarium

Pay-per-request payments on **Shibarium (chain 109)** with the [x402 protocol](https://www.x402.org): an app or API answers `402 Payment Required`, the payer signs once, and this facilitator verifies the payment and settles it on chain. It works for people and AI agents paying in USDC, USDT, DAI, SHIB, TREAT or WBONE.

This is the official **[x402-rs](https://github.com/x402-rs/x402-rs) v2.0.2**, plus:

- Shibarium registered as a known network (`shibarium` / `eip155:109`), with its bridged USDC (Permit2), so servers built with x402-rs can price routes on Shibarium directly;
- a ready Shibarium config, `docker-compose.yml`, and this guide;
- a config for [every chain SHIB is on](#all-shib-chains), and three safeguards for running it: a token allowlist, a cap on what one settlement can cost, and a startup that skips an unreachable chain instead of stopping.

It speaks **x402 v2**, the version in Coinbase's current spec and SDKs, with the `exact` scheme and the **Permit2** transfer method. Upstream's own README is in [`docs/UPSTREAM_README.md`](docs/UPSTREAM_README.md).

Public instance, Shibarium only: `https://scan.shibfun.app/x402`. For the other chains, [run your own](#all-shib-chains). · Status page: [shibwatch.shibfun.app/x402](https://shibwatch.shibfun.app/x402)

## Run it

You need Docker (or Rust 1.93+) and a fresh wallet with a little BONE for gas.

```bash
git clone https://github.com/Testingtester2/X402
cd X402
cp shibarium/.env.example shibarium/.env   # put a NEW private key in it, made only for this
docker compose up -d --build
curl -s localhost:8080/supported
```

```json
{"kinds":[{"x402Version":2,"scheme":"exact","network":"eip155:109","extra":{}}],
 "extensions":[],"signers":{"eip155:109":["0xYourGasWallet"]}}
```

From source instead: `cargo run --release -p x402-facilitator -- --config shibarium/config.json` with `FACILITATOR_PRIVATE_KEY` in the environment.

**The gas wallet** (`FACILITATOR_PRIVATE_KEY`) sends every settlement, so it needs BONE. It never holds the tokens being paid; they go straight from payer to recipient. Use a key made for this alone, keep it out of git, and top it up as payments come in. Several keys can be listed under `signers`.

**Exposing it publicly:** put it behind a reverse proxy with TLS, allow `POST /verify` and `POST /settle` with a small body limit (16 KB) and a strict per-IP rate limit, and `GET /supported` and `/health` more loosely. Settle simulates every payment before sending, so invalid ones cost no gas.

## How a payment works

1. **Ask.** The server answers `402` with what it wants:

   ```json
   {
     "x402Version": 2,
     "resource": { "url": "https://your.app/api/report" },
     "accepts": [{
       "scheme": "exact",
       "network": "eip155:109",
       "asset": "0xf010f12dcA0b96D2d6685bf4dB3dbB4Ad500B6Ad",
       "amount": "10000",
       "payTo": "0xYourPayoutAddress",
       "maxTimeoutSeconds": 60,
       "extra": { "assetTransferMethod": "permit2" }
     }]
   }
   ```

2. **Sign.** The payer signs a Permit2 `PermitWitnessTransferFrom` (spender: the x402 proxy, witness: `to` and `validAfter`). No gas.
3. **Verify.** The server sends the signed payload to `POST /verify`. The facilitator checks the recipient, token, amount, network, timing, balance, Permit2 allowance and signature, and simulates the transfer.
4. **Settle.** After serving the request, the server calls `POST /settle`. The facilitator sends `x402ExactPermit2Proxy.settle`, which pays exactly the recipient the payer signed for.

Coinbase's x402 SDKs (`@x402/*`, Python, Go) do steps 1, 2 and the server side for you.

### One-time setup for payers

Permit2 needs one `approve` per token before the first payment:

```
TOKEN.approve(0x000000000022D473030F116dDEE9F6B43aC78BA3, <amount or max>)
```

After that every payment is a signature only. ShibWatch has a button for it: [shibwatch.shibfun.app/x402](https://shibwatch.shibfun.app/x402).

**Native BONE can't be paid directly** (it's the gas token, with no `allowance`); wrap it to WBONE first, as with ETH and WETH.

## Shibarium contracts

All at their canonical cross-chain addresses:

| Contract | Address |
|---|---|
| Permit2 (Uniswap) | `0x000000000022D473030F116dDEE9F6B43aC78BA3` |
| x402ExactPermit2Proxy | `0x402085c248EeA27D92E8b30b2C58ed07f9E20001` |
| EIP-6492 signature validator | `0xdAcD51A54883eb67D95FAEb2BBfdC4a9a6BD2a3B` |
| Multicall3 | `0xcA11bde05977b3631167028862bE2a173976CA11` |

The proxy's bytecode is identical to Coinbase's on Base. Permit2 differs only by its chain ID and cached domain separator, as on every chain.

## Payment tokens

Any standard ERC-20 works through Permit2. Known good on Shibarium:

| Token | Address | Decimals |
|---|---|---|
| USDC | `0xf010f12dcA0b96D2d6685bf4dB3dbB4Ad500B6Ad` | 6 |
| USDT | `0xaB082b8ad96c7f47ED70ED971Ce2116469954cFB` | 6 |
| DAI | `0x0726959d22361B79e4D50A5D157b044A83eC870d` | 18 |
| SHIB | `0x495eea66B0f8b636D441dC6a98d8F5C3D455C4c0` | 18 |
| TREAT | `0x506d8d2d9c715Eb34F514cc3EF48C7aBD19e2bc7` | 18 |
| WBONE | `0xC76F4c819D820369Fb2d7C1531aB3Bb18e6fE8d8` | 18 |

## All Shib chains

`shibarium/config.multichain.json` settles SHIB and BONE on the 8 chains that already have the x402 contracts: Shibarium, Ethereum, Base, Arbitrum, BNB Chain, Polygon, Avalanche and Celo, plus TREAT on Ethereum and Shibarium. `shibarium/config.all.json` adds Optimism, Gnosis, Mantle, Linea, Scroll and Solana, which need the extra steps below. The addresses are the ones in Chainlink's CCIP directory.

| Chain | Network | SHIB | BONE |
|---|---|---|---|
| Shibarium | `eip155:109` | see [Payment tokens](#payment-tokens) | WBONE |
| Ethereum | `eip155:1` | `0x95aD61b0a150d79219dCF64E1E6Cc01f0B64C4cE` | `0x9813037ee2218799597d83D4a5B6F3b6778218d9` |
| OP Mainnet | `eip155:10` | `0x72cc27124EA2d36AC13D502C7EBdF28cEF90c31c` | `0x4A7961249E49642474f9161f245Fc52D59F14113` |
| BNB Chain | `eip155:56` | `0xEc59dE82FFf1959E92b91daB975e4564FC3447cC` | `0xF543915698bf89BD6d429adC79577d75DA2FA1fd` |
| Gnosis | `eip155:100` | `0xAE2e513aC868D27Bf8d697d165bB2e91C1AEA0F0` | `0x50E23d57309C61eab3D3d1EfE5DC02A36f945027` |
| Polygon | `eip155:137` | `0x7627D9C9b045A26672D57741C896B2A48844168D` | `0x56357929B7d7720ac19ad55c923E85EdAC4Fc5D3` |
| Mantle | `eip155:5000` | `0x4d8E5D0c79B02A37074025B4C10854df01f33a3F` | `0x79a7d4EF9870474F18A88524Bf2349393B0C2e03` |
| Base | `eip155:8453` | `0x9Ded28d9EC69F97efd718CE768dc39D78fd014F8` | `0x88B81FD1753FEF7bbFf3BbC65E4Ba73a28CC9449` |
| Arbitrum One | `eip155:42161` | `0xB359155378FF5E2837f12ed0bee5168123c88ACC` | `0x387090cDEa72d6Ab1598394d45c5B3e05616f15D` |
| Celo | `eip155:42220` | `0xf5607d767CCa3789CAe872A33E3cfb76cFbaaaA2` | `0xD301a90cb3C7a9253305af30D92dd2C1FD1e704E` |
| Avalanche | `eip155:43114` | `0x2f643d728926C20269f0A04931dd7b4b6B650204` | `0xec0CA5d2F362A826fa8F53C89A5Ce1C17CD604fa` |
| Linea | `eip155:59144` | `0xC52F506591eb89c04620D47B895d5f951efAd4b4` | `0xDd2D32Fea6e166fA53DEe5c1584456c0e8A889f5` |
| Scroll | `eip155:534352` | `0x6F7408DAc37a36cD35B5c3Bc2829f60C30E83315` | `0x010c6F656E06f12BB3b115FCBC9ca282654795D2` |
| Solana | `solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp` | `shib5gSoVKPjwkXrxRk7SbQFzb2R9rQB3TgQWYX4RwW` | |

TREAT on Ethereum is `0xa02C49Da76A085e4E1EE60A6b920dDbC8db599F4`.

**The recipient gets 99% on the CCIP chains.** Outside Ethereum and Shibarium, the SHIB and BONE contracts themselves send 1% of every transfer to the token's treasury. A 25 SHIB payment delivers 24.75. That is the token, not x402 or this facilitator. Ask for 1% more if you need an exact amount.

**To run it**, with your own wallet paying the gas:

```bash
cp shibarium/.env.example shibarium/.env   # put a NEW private key in it, made only for this
CONFIG=config.multichain.json docker compose up -d --build
curl -s localhost:8080/supported
```

The same key is used on every EVM chain. Send its address a little gas on each chain you want; without gas a chain is listed but can't settle. Keep the balances small: they are the most a flood of settlements could ever spend. To drop a chain, remove its entries under `chains` and `schemes`.

For `config.all.json`, also deploy the missing contracts on Optimism, Gnosis, Mantle, Linea and Scroll with `shibarium/deploy-contracts.mjs` (dry run by default), set `SOLANA_FACILITATOR_KEY` (base58, 64 bytes), and build with the `chain-solana` feature.

A chain whose contracts are missing or whose RPC is down is logged and left out of `/supported`; restart to pick it up.

**Settings this adds:**

| Setting | Where | What it does |
|---|---|---|
| `allowed_assets` | `v2-eip155-exact` scheme config | Only settle these tokens. The facilitator pays the gas, so on expensive chains a hostile token contract is a way to burn it. |
| `allowedAssets` | `v2-solana-exact` scheme config | The same, for mints. |
| `max_tx_fee_gwei` | each `eip155` chain | Refuse a settlement whose gas limit x gas price is above this many gwei of the native token. |

## Tested on Shibarium

With real Coinbase-format Permit2 signatures, `/verify` rejects a swapped token, a changed recipient (in the signature or after signing), an underpayment and a wrong network, each with its own reason, and returns `insufficient_funds` / `permit2_allowance_required` for a payer who hasn't funded or approved. On local forks of all 13 EVM chains, SHIB and BONE (and TREAT where it exists) were verified and settled through this facilitator, and a replay of each payment was refused. Solana starts and is listed, but has not settled a payment yet. Unit tests: `cargo test -p x402-types -p x402-chain-eip155`.

## Staying current

This tree is upstream `x402-rs` at commit `e75adda` (v2.0.2). The Shibarium additions are small (`crates/x402-types/src/networks.rs`, `crates/chains/x402-chain-eip155/src/networks.rs`, `shibarium/`, `docker-compose.yml`, this README), so moving to a newer upstream release is a copy plus those files and the safeguards (`facilitator/src/chain.rs`, `facilitator/src/config.rs`, the EVM and Solana facilitator modules).

## License

Apache-2.0, as upstream. See [LICENSE](LICENSE).
