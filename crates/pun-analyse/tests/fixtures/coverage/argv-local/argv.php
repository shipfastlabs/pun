<?php

namespace ArgvLocal;

class Input
{
	public function has(string $option): bool
	{
		return true;
	}
}

function parallel(): bool
{
	$argv = new Input;

	if ($argv->has('--parallel')) {
		return true;
	}

	return $argv->has('-p');
}

function counted(): int
{
	$argc = 3;

	while ($argc > 0) {
		$argc--;
	}

	return $argc;
}

function parameter(array $argv): int
{
	if ($argv === []) {
		return 0;
	}

	return count($argv);
}

function unassigned(): int
{
	if ($argc > 1) {
		return $argc;
	}

	return $argv === null ? 1 : 2;
}

function unassignedLater(): void
{
	if ($argv !== null) {
		$argv = [];
	}
}

echo $argc;
