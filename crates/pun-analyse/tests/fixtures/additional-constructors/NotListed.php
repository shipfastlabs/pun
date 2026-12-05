<?php

namespace App;

final class NotListed
{
    public readonly int $count;

    public function init(int $count): void
    {
        $this->count = $count;
    }
}
