<?php
$list = [];
for ($i = 0; $i < 1000; $i++) {
    $list[] = $i;
}
$total = 0;
for ($r = 0; $r < 1500; $r++) {
    $total += array_reduce(
        array_filter(array_map(fn($x) => $x * 2 + $r, $list), fn($x) => $x % 3 == 0),
        fn($a, $b) => $a + $b,
        0,
    );
}
echo $total, "\n";
