<?php
$items = [];
for ($i = 0; $i < 2000; $i++) {
    $items[] = [
        "id" => $i,
        "name" => "item $i",
        "price" => $i * 1.25,
        "tags" => ["a", "b"],
        "on" => true,
    ];
}
$total = 0;
for ($r = 0; $r < 60; $r++) {
    $t = json_encode(["items" => $items]);
    $total += strlen($t) + count(json_decode($t, true)["items"]);
}
echo $total, "\n";
