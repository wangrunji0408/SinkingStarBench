// Observe original particle requests; ordinary replays take the fast path.
Lsound_observer:
 pushfq
 cmpb $2,Lobserve(%rip)
 jne Lsound_return
 callq Lobserve_sound
Lsound_return:
 popfq
 ret
Lobserve_sound:
 pushq %rax
 movq Lsound_fn(%rip),%rax
 jmp Lsave_observer
Lparticle_observer:
 pushfq
 cmpb $0,Lobserve(%rip)
 je Lparticle_continue
 callq Lobserve_particle
 jmp Lparticle_continue
Lobserve_particle:
 pushq %rax
 movq Lobserve_fn(%rip),%rax
Lsave_observer:
 pushq %rbx
 pushq %rcx
 pushq %rdx
 pushq %rsi
 pushq %rdi
 pushq %r8
 pushq %r9
 pushq %r10
 pushq %r11
 leaq 96(%rsp), %rdi
 movq %rdx,%rsi
 movq %r8,%rdx
 movq %r9,%rcx
 subq $256,%rsp
 .irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15
 movups %xmm\n,16*\n(%rsp)
 .endr
 movq %rsp,%rbx
 movq Lhostsp(%rip),%rsp
 andq $-16,%rsp
 callq *%rax
 movq %rbx,%rsp
 .irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15
 movups 16*\n(%rsp),%xmm\n
 .endr
 addq $256,%rsp
 popq %r11
 popq %r10
 popq %r9
 popq %r8
 popq %rdi
 popq %rsi
 popq %rdx
 popq %rcx
 popq %rbx
 popq %rax
 ret
Lparticle_continue:
 popfq
 pushq %r15
 pushq %r14
 pushq %r13
 jmp Lparticle_resume
Lactivator_observer:
 pushfq
 cmpb $0,Lobserve(%rip)
 je Lactivator_continue
 pushq %rdx
 pushq %r8
 movq %rbp,%rdx
 movq %r13,%r8
 callq Lobserve_activator
 popq %r8
 popq %rdx
Lactivator_continue:
 popfq
 movl $0,0x394(%rbp)
 jmp Lactivator_resume
Lobserve_activator:
 pushq %rax
 movq Lactivator_fn(%rip),%rax
 jmp Lsave_observer
Lclone_observer:
 // Undo restores animation state even when no movie is being recorded.
 jmp Lclone_observed
Lclone_continue:
 pushq %r15
 pushq %r14
 pushq %r13
 pushq %r12
 jmp Lclone_resume
Lclone_observed:
 pushq %rsi
 pushq %rdi
 subq $40,%rsp
 movq %rdx,%rsi
 movq %r8,%rdi
 callq Lclone_continue
 movq %rsi,%rdx
 movq %rdi,%r8
 callq Lobserve_clone
 addq $40,%rsp
 popq %rdi
 popq %rsi
 ret
Lobserve_clone:
 pushq %rax
 movq Lclone_fn(%rip),%rax
 jmp Lsave_observer
Ladult_observer:
 pushfq
 pushq %rdx
 movq %rbx,%rdx
 callq Lobserve_adult
 popq %rdx
 popfq
 movss 0x48(%rsi),%xmm2
 jmp Ladult_resume
Lobserve_adult:
 pushq %rax
 movq Ladult_fn(%rip),%rax
 jmp Lsave_observer
Lsound_fn: .quad CNAME(star_sound_event)
Lobserve_fn: .quad CNAME(star_particle_event)
Lactivator_fn: .quad CNAME(star_activator_event)
Lclone_fn: .quad CNAME(star_clone_animation)
Ladult_fn: .quad CNAME(star_adult_dragon_animation)
STAR_BRIDGE
Lobserve: .byte 0
.data
.globl CNAME(observe_flag)
CNAME(observe_flag): .quad Lobserve
STAR_GLUE
