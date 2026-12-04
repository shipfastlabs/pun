<?php

declare(strict_types=1);

namespace Oracle\AlwaysTrueNullableCoalesced;

class Open
{
}

function label(?Open $obj): string
{
    $label = $obj->value ?? 'none';
    $v = $obj->value;

    if ($v === null) {
        return 'empty';
    }

    return $label;
}
