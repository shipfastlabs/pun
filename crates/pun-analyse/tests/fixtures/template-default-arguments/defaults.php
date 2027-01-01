<?php

declare(strict_types=1);

namespace TemplateDefaultArguments;

class Base
{
}

class Child extends Base
{
}

/**
 * @template TModel of Base
 * @template-covariant TResult of TModel|null = TModel|null
 */
class Box
{
}

/**
 * A default may name a template that is filled from a default itself, declared before or after it.
 *
 * @template TFirst
 * @template TSecond = TFirst
 * @template TThird = list<TSecond>
 */
class Chain
{
}

/** @param Box<Child> $box */
function omitted(Box $box): void
{
}

/** @param Box<Child, Child> $box */
function given(Box $box): void
{
}

/** @param Box<\stdClass> $box */
function outsideTheBound(Box $box): void
{
}

/** @return Box<Child> */
function returned(): Box
{
}

/** @param Box<Child> $box */
function described(\stdClass $box): void
{
}

/** @param Chain<int> $chain */
function chained(\stdClass $chain): void
{
}
