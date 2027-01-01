<?php

namespace EvalThrowPoint;

function a(): void
{
	try {
		$code = <<<PHP
			class X {}
			PHP;
		eval($code);
	} catch (\ParseError $e) {
		echo $code;
	}
}

function b(string $name): void
{
	try {
		$code = strtoupper($name);
		eval($code);
	} catch (\ParseError $e) {
		echo $code;
	}
}

function c(string $name): void
{
	try {
		$code = "class {$name} {}";
		eval($code);
	} catch (\ParseError $e) {
		echo $code;
	}
}

function d(string $name): void
{
	try {
		$code = 'x';
		echo $name;
	} catch (\Exception $e) {
		echo $code;
	}
}

function e(string $name): void
{
	try {
		$code = 'x';
		eval($code);
	} catch (\ParseError $e) {
		echo $code;
	}
}

function f(string $name): void
{
	try {
		$code = 'x';
		$other = new \stdClass();
		eval($code);
	} catch (\ParseError $e) {
		echo $code;
	}
}

function included(string $file): void
{
	try {
		$path = __DIR__ . '/' . $file;
		require $path;
	} catch (\Throwable $e) {
		echo $path;
	}
}

function includedAfterCall(string $file): void
{
	try {
		$path = strtolower($file);
		require $path;
	} catch (\Throwable $e) {
		echo $path;
	}
}

function afterInclude(string $file): void
{
	try {
		include $file;
		$path = $file;
	} catch (\Exception $e) {
		echo $path;
	}
}

function afterEval(string $code): void
{
	try {
		eval($code);
		$path = $code;
	} catch (\Exception $e) {
		echo $path;
	}
}
