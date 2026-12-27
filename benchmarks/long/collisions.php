<?php
$c = [];
for ($i = 0; $i < 250; $i++) {
    $c[] = (object) ["x" => ($i * 37) % 800, "y" => ($i * 91) % 600, "radius" => 5 + ($i % 10)];
}
$hits = 0;
for ($f = 0; $f < 200; $f++) {
    for ($i = 0; $i < count($c); $i++) {
        $a = $c[$i];
        $a->x = ($a->x + 3) % 800;
        for ($j = $i + 1; $j < count($c); $j++) {
            $b = $c[$j];
            $dx = $a->x - $b->x;
            $dy = $a->y - $b->y;
            $r = $a->radius + $b->radius;
            if ($dx * $dx + $dy * $dy < $r * $r) {
                $hits = $hits + 1;
            }
        }
    };
}
echo $hits, "\n";
