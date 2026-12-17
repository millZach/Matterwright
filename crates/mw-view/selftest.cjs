// Exercise the exact inline script in CI without a browser or GPU.
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const html = fs.readFileSync(path.join(__dirname, "src/viewer.html"), "utf8");
const script = html.split("<script>")[1].split("</script>")[0];
console.log(vm.runInNewContext(script + "\nselftest()", {TextEncoder, TextDecoder}));
