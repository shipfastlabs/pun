<?php

declare(strict_types=1);

namespace MorphToThis;

class UniversityCourse {}
class EnglishCourse {}

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class MorphTo
{
    /**
     * @param array<class-string, list<string>> $relations
     * @return $this
     */
    public function morphWith(array $relations): static
    {
        return $this;
    }

    /** @return $this */
    public function withFeesAfterSale(): static
    {
        return $this;
    }

    /** @return $this */
    public function withTrashed(): static
    {
        return $this;
    }
}

class Application
{
    /** @return MorphTo<mixed, $this> */
    public function morphTo(): MorphTo
    {
        return new MorphTo();
    }

    /**
     * @return MorphTo<UniversityCourse|EnglishCourse, $this>
     */
    public function courseable(): MorphTo
    {
        /** @var MorphTo<UniversityCourse|EnglishCourse, $this> */
        $relation = $this->morphTo()->morphWith([
            UniversityCourse::class => ['subject', 'level'],
            EnglishCourse::class => ['level'],
        ]);

        \PHPStan\dumpType($relation);
        \PHPStan\dumpType($relation->withFeesAfterSale()->withTrashed());

        return $relation->withFeesAfterSale()->withTrashed();
    }

    /**
     * @return MorphTo<EnglishCourse, $this>
     */
    public function mismatched(): MorphTo
    {
        /** @var MorphTo<UniversityCourse|EnglishCourse, $this> $relation */
        $relation = $this->morphTo();

        return $relation->withTrashed();
    }
}

final class FinalApplication
{
    /**
     * @return MorphTo<UniversityCourse, $this>
     */
    public function courseable(): MorphTo
    {
        /** @var MorphTo<UniversityCourse, $this> $relation */
        $relation = new MorphTo();

        \PHPStan\dumpType($relation->withTrashed());

        return $relation->withTrashed();
    }
}

/**
 * @template T
 */
class Node
{
    /** @return $this */
    public function selfRef(): static
    {
        return $this;
    }

    /** @return Node<$this> */
    public function wrap(): Node
    {
        return new Node();
    }

    public function test(): void
    {
        /** @var Node<$this> $node */
        $node = new Node();

        \PHPStan\dumpType($node->selfRef());
        \PHPStan\dumpType($node->selfRef()->wrap());
    }
}
