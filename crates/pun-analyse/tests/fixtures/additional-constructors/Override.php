<?php

namespace App;

class Base
{
    public readonly int $base;

    public function boot(): void
    {
        $this->base = 1;
    }
}

final class Child extends Base
{
    public readonly int $own;

    public function boot(): void
    {
        parent::boot();
        $this->own = 2;
    }
}
