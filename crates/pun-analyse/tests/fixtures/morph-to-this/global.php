<?php

declare(strict_types=1);

use MorphToThis\MorphTo;
use MorphToThis\UniversityCourse;

function morph_to_this_outside(): void
{
    /** @var MorphTo<UniversityCourse, static> $relation */
    $relation = new MorphTo();

    \PHPStan\dumpType($relation->withTrashed());
}
