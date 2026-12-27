<?php
$w = [];
for ($i = 0; $i < 5000; $i++) {
    $w[] = "w" . strval(($i * 7919) % 1000);
}
$t = implode(" ", $w);
$total = 0;
for ($r = 0; $r < 100; $r++) {
    $c = [];
    foreach (explode(" ", $t) as $x) {
        $c[$x] = ($c[$x] ?? 0) + 1;
    }
    foreach ($c as $k => $v) {
        $total += $v * strlen($k);
    }
}
echo $total, "\n";
