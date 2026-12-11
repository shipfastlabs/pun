<?php

namespace App;

trait Boots
{
    public function wire(): void
    {
        $this->wired = 1;
    }
}

final class UsesTrait
{
    use Boots;

    public readonly int $wired;
}
