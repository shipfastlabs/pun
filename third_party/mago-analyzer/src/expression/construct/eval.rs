use mago_allocator::Arena;
use mago_codex::ttype::get_mixed;
use mago_codex::ttype::get_string;
use mago_span::HasSpan;
use mago_syntax::cst::EvalConstruct;

use crate::analyzable::Analyzable;
use crate::artifacts::AnalysisArtifacts;
use crate::artifacts::VariableThrowKind;
use crate::common::construct::ConstructInput;
use crate::common::construct::analyze_construct_inputs;
use crate::context::Context;
use crate::context::block::BlockContext;
use crate::error::AnalysisError;

impl<'ast, 'arena> Analyzable<'ast, 'arena> for EvalConstruct<'arena> {
    fn analyze<'ctx, A>(
        &'ast self,
        context: &mut Context<'ctx, 'arena, A>,
        block_context: &mut BlockContext<'ctx>,
        artifacts: &mut AnalysisArtifacts,
    ) -> Result<(), AnalysisError>
    where
        A: Arena,
    {
        analyze_construct_inputs(
            context,
            block_context,
            artifacts,
            "eval",
            self.eval.span,
            ConstructInput::Expression(self.value),
            &get_string(),
            false, // is_variadic
            false, // is_optional
            true,  // has_side_effects
        )?;

        // EvalHandler: the evaluated code may throw anything, from the scope after its argument
        if block_context.flags.inside_try() {
            artifacts
                .variable_throw_scopes
                .entry((self.span(), VariableThrowKind::Implicit))
                .or_default()
                .insert(mago_word::word(b"Throwable"), block_context.variable_scope());
        }

        artifacts.set_expression_type(self, get_mixed());

        Ok(())
    }
}
