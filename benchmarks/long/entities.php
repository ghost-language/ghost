<?php
class Entity
{
    public $x, $y, $vx, $vy;
    function __construct($x, $y, $vx, $vy)
    {
        $this->x = $x;
        $this->y = $y;
        $this->vx = $vx;
        $this->vy = $vy;
    }
    function update($dt)
    {
        $this->x = $this->x + $this->vx * $dt;
        $this->y = $this->y + $this->vy * $dt;
        if ($this->x > 800 || $this->x < 0) {
            $this->vx = -$this->vx;
        }
        if ($this->y > 600 || $this->y < 0) {
            $this->vy = -$this->vy;
        }
    }
}
$e = [];
for ($i = 0; $i < 1000; $i++) {
    $e[] = new Entity($i % 800, $i % 600, ($i % 7) * 10.5, ($i % 5) * 9.5);
}
for ($f = 0; $f < 4000; $f++) {
    foreach ($e as $x) {
        $x->update(0.016);
    };
}
echo (int) floor($e[10]->x * 1000), "\n";
