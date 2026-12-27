<?php
$t = 0;
for ($i = 0; $i < 1000000; $i++) {
    $s = "Score: $i";
    $h = "HP " . strval($i % 100) . "/100";
    $t = $t + strlen($s) + strlen($h);
}
echo $t, "\n";
