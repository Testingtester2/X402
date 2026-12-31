// Deploys the x402 contracts that a chain is missing, at the same addresses as everywhere else.
//
// Both go through the public CREATE2 factory with fixed calldata (contracts.json, copied from the
// transactions that deployed them on Shibarium), so the sender cannot change the address or the
// code. Anyone can run this. The sender only pays gas, well under a dollar for all five chains.
//
//   npm i viem
//   node --env-file=shibarium/.env shibarium/deploy-contracts.mjs          dry run, sends nothing
//   node --env-file=shibarium/.env shibarium/deploy-contracts.mjs --send   deploys what is missing
//
// Uses FACILITATOR_PRIVATE_KEY and the RPCs in config.multichain.json.
import { readFileSync } from "node:fs";
import { createPublicClient, createWalletClient, formatEther, http } from "viem";
import { privateKeyToAccount } from "viem/accounts";

const read = (name) => JSON.parse(readFileSync(new URL(name, import.meta.url)));
const contracts = read("contracts.json");
const { chains } = read(process.env.CONFIG ?? "config.multichain.json");
const send = process.argv.includes("--send");
const account = privateKeyToAccount(process.env.FACILITATOR_PRIVATE_KEY);
console.log(`sender ${account.address}${send ? "" : " (dry run)"}`);

for (const [id, conf] of Object.entries(chains)) {
  if (!id.startsWith("eip155:")) continue;
  const transport = http(conf.rpc[0].http);
  const client = createPublicClient({ transport });
  try {
    const chainId = await client.getChainId();
    if (`eip155:${chainId}` !== id) throw new Error(`RPC is on chain ${chainId}`);
    for (const { name, address, factory, data } of contracts) {
      if (await client.getCode({ address })) continue;
      const tx = { to: factory, data };
      const { data: predicted } = await client.call({ ...tx, account });
      if (predicted?.toLowerCase() !== address.toLowerCase()) throw new Error(`${name} would land at ${predicted}`);
      const [gas, gasPrice, balance] = await Promise.all([
        client.estimateGas({ ...tx, account: "0x0000000000000000000000000000000000000001" }),
        client.getGasPrice(),
        client.getBalance({ address: account.address }),
      ]);
      const line = `${id} ${name}: needs about ${formatEther(gas * gasPrice)}, sender has ${formatEther(balance)}`;
      if (!send) {
        console.log(line);
        continue;
      }
      const wallet = createWalletClient({ account, transport });
      const hash = await wallet.sendTransaction({ ...tx, chain: null });
      const receipt = await client.waitForTransactionReceipt({ hash });
      if (receipt.status !== "success" || !(await client.getCode({ address }))) throw new Error(`${name} failed: ${hash}`);
      console.log(`${id} ${name} deployed at ${address}: ${hash}`);
    }
  } catch (e) {
    console.error(`${id} ${e.shortMessage ?? e.message}`);
    process.exitCode = 1;
  }
}
