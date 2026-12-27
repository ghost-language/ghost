<?php
$t = 0;
for ($i = 0; $i < 10000000; $i++) {
    $t = $t + sin($i * 0.01);
}
echo (int) floor($t * 1000), "\n";
