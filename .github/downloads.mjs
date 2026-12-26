// How often Diskghost was downloaded: every file of every release on GitHub, and
// the three packages on crates.io. Prints what the badge in the README reads
// (https://shields.io/badges/endpoint-badge). An answer that is missing or no
// number ends it with an error: the badge then keeps the number it has.

const repo = process.env.GITHUB_REPOSITORY || "kingchenc/diskghost";
const packages = ["diskghost", "diskghost-gui", "diskghost-core"];

async function json(url, headers = {}) {
  const answer = await fetch(url, { headers: { "User-Agent": "downloads-badge", ...headers } });
  if (!answer.ok) throw new Error(`${url}: ${answer.status}`);
  return answer.json();
}

function count(n, of) {
  if (!Number.isSafeInteger(n) || n < 0) throw new Error(`no number for ${of}: ${n}`);
  return n;
}

const token = process.env.GH_TOKEN;
let total = 0;
for (let page = 1; ; page++) {
  const releases = await json(
    `https://api.github.com/repos/${repo}/releases?per_page=100&page=${page}`,
    token ? { Authorization: `Bearer ${token}` } : {},
  );
  for (const r of releases) for (const a of r.assets) total += count(a.download_count, a.name);
  if (releases.length < 100) break;
}
console.error(`GitHub: ${total}`);
for (const name of packages) {
  const n = count((await json(`https://crates.io/api/v1/crates/${name}`)).crate.downloads, name);
  console.error(`${name}: ${n}`);
  total += n;
}

const short = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });
const badge = { schemaVersion: 1, label: "downloads", message: short.format(total), color: "5b95ff" };
console.log(JSON.stringify(badge));
