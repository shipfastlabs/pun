<?php declare(strict_types = 1);

namespace VarTagChangedExpressions;

function throws(\Exception $e): void
{
	/** @var string */
	throw $e;
}

function narrows(\Exception $e): void
{
	/** @var \RuntimeException */
	throw $e;
}

function retypes(int $count, string $name): string
{
	/** @var int<0, max> $count */
	echo $count;

	/** @var array<string> $name */
	echo $name;

	return $name;
}

function unknown(): int
{
	/** @var int $missing */
	return 1;
}
