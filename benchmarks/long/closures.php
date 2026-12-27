<?php
function counter()
{
    $n = 0;
    return function () use (&$n) {
        $n++;
        return $n;
    };
}
$t = 0;
for ($i = 0; $i < 100000; $i++) {
    $c = counter();
    for ($j = 0; $j < 20; $j++) {
        $t += $c();
    }
}
echo $t, "\n";
