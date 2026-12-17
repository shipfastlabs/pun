<?php

namespace App;

abstract readonly class Node
{
    public ?Node $parent;

    public ?Node $next;

    public function attach(?Node $parent, ?Node $next): void
    {
        $this->parent = $parent;
        $this->next = $next;
    }
}

final readonly class Leaf extends Node
{
    public int $depth;
}
