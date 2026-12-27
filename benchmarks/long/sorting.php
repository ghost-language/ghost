<?php
$seed = 1;
function nxt()
{
    global $seed;
    $seed = ($seed * 16807) % 2147483647;
    return $seed;
}
$sum = 0;
for ($r = 0; $r < 20; $r++) {
    $l = [];
    for ($i = 0; $i < 20000; $i++) {
        $l[] = (object) ["key" => nxt() % 100000];
    }
    $a = $l;
    usort($a, fn($a, $b) => $a->key - $b->key);
    $sum += $a[100]->key + $a[19999]->key;
    $n = array_map(fn($x) => $x->key, $l);
    sort($n);
    $sum += $n[5000];
}
echo $sum, "\n";
