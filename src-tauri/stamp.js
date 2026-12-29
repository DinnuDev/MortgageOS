// Gives this build its version: major and minor from Cargo.toml, last number from GitHub's build number.
// Usage: node src-tauri/stamp.js <build number>. Prints the version. For a bigger release, change major or minor in Cargo.toml.
const fs = require('fs'), path = require('path');
const at = f => path.join(__dirname, '..', f), build = process.argv[2];
if (!/^\d+$/.test(build || '')) throw new Error('Give the build number.');
const edit = (f, re, to) => {
  const s = fs.readFileSync(at(f), 'utf8');
  if (!re.test(s)) throw new Error(`No version found in ${f}.`);
  re.lastIndex = 0;
  fs.writeFileSync(at(f), s.replace(re, to));
};
const [, base] = fs.readFileSync(at('Cargo.toml'), 'utf8').match(/^version = "(\d+\.\d+)\.\d+"/m);
const version = `${base}.${build}`;
edit('Cargo.toml', /^version = "[^"]+"/m, `version = "${version}"`);
edit('src-tauri/tauri.conf.json', /"version": "[^"]+"/, `"version": "${version}"`);
edit('Cargo.lock', /(name = "(?:mortgage-app|mortgage-domain|mortgageos|mos-devserver)"\r?\nversion = )"[^"]+"/g, `$1"${version}"`);
console.log(version);
