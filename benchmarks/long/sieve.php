<?php
function sieve($n)
{
    $f = [];
    for ($i = 0; $i <= $n; $i++) {
        $f[] = true;
    }
    $c = 0;
    for ($i = 2; $i <= $n; $i++) {
        if ($f[$i]) {
            $c++;
            for ($j = $i * $i; $j <= $n; $j += $i) {
                $f[$j] = false;
            }
        }
    }
    return $c;
}
$t = 0;
for ($r = 0; $r < 10; $r++) {
    $t += sieve(500000);
}
echo $t, "\n";
