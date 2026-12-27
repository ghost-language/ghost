<?php
$s = "";
for ($i = 0; $i < 300000; $i++) {
    $s .= "ab";
}
$c = 0;
for ($i = 0; $i < strlen($s); $i++) {
    if ($s[$i] == "a") {
        $c++;
    }
}
for ($r = 0; $r < 200; $r++) {
    $c += strlen(str_replace("ab", "xyz", $s)) % 7;
    $p = strpos(strtoupper($s), "ZZ");
    $c += $p === false ? -1 : $p;
}
echo $c, "\n";
