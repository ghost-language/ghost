<?php
$n = 400;
$ins = 0;
for ($y = 0; $y < $n; $y++) {
    for ($x = 0; $x < $n; $x++) {
        $cr = (2.0 * $x) / $n - 1.5;
        $ci = (2.0 * $y) / $n - 1.0;
        $zr = 0.0;
        $zi = 0.0;
        $i = 0;
        while ($i < 100 && $zr * $zr + $zi * $zi < 4.0) {
            $t = $zr * $zr - $zi * $zi + $cr;
            $zi = 2.0 * $zr * $zi + $ci;
            $zr = $t;
            $i++;
        }
        if ($i == 100) {
            $ins++;
        }
    };
}
echo $ins, "\n";
