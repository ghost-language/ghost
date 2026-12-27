<?php
class P
{
    public $x, $y, $vx, $vy, $life;
    function __construct($x, $y, $vx, $vy, $l)
    {
        $this->x = $x;
        $this->y = $y;
        $this->vx = $vx;
        $this->vy = $vy;
        $this->life = $l;
    }
    function update()
    {
        $this->vy = $this->vy + 1;
        $this->x = $this->x + $this->vx;
        $this->y = $this->y + $this->vy;
        $this->life = $this->life - 1;
    }
}
$seed = 1;
function random($l)
{
    global $seed;
    $seed = ($seed * 1103 + 12345) % 65536;
    return $seed % $l;
}
$ps = [];
$c = 0;
for ($f = 0; $f < 600; $f++) {
    for ($i = 0; $i < 25; $i++) {
        $ps[] = new P(400, 300, random(9) - 4, 0 - random(20), 30 + random(20));
    }
    $a = [];
    foreach ($ps as $p) {
        $p->update();
        if ($p->life > 0) {
            $a[] = $p;
        }
    }
    $ps = $a;
    foreach ($ps as $p) {
        $c = ($c + $p->x + $p->y) % 1000003;
    }
}
echo count($ps), " ", $c, "\n";
