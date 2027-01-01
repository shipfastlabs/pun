<?php

namespace ClassStringWildcard;

class Box
{
	/** @param class-string<*> $class */
	public function __construct(public string $class)
	{
	}
}

/**
 * @param class-string<*> $class
 * @return class-string<*>|null
 */
function resolve(string $class): ?string
{
	return $class;
}

/** @param array<class-string<*>> $classes */
function many(array $classes): void
{
	foreach ($classes as $class) {
		resolve($class);
	}
}

function callers(string $name, Box $box): void
{
	resolve($name);
	resolve(\stdClass::class);
	resolve(resolve($box->class) ?? \stdClass::class);
	new Box($name);
	new Box(Box::class);
	many([$name, \stdClass::class]);
}
