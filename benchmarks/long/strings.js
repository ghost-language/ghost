let s = "";
for (let i = 0; i < 300000; i++) s += "ab";
let c = 0;
for (let i = 0; i < s.length; i++) if (s[i] == "a") c++;
for (let r = 0; r < 200; r++) {
    c += s.replaceAll("ab", "xyz").length % 7;
    c += s.toUpperCase().indexOf("ZZ");
}
console.log(c);
