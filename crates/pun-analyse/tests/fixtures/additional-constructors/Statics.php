<?php

namespace App;

final class Built
{
    public readonly int $size;

    public static function make(int $size): self
    {
        $built = new self();
        $built->size = $size;

        return $built;
    }

    private function fill(int $size): void
    {
        $this->size = $size;
    }

    public function refill(int $size): void
    {
        $this->fill($size);
    }
}
