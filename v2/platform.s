// Fixed game platform functions. Preserve guest state as the reference hooks do.
Lsqrt:
 movups %xmm0,-16(%rsp)
 sqrtsd %xmm1,%xmm0
 movsd %xmm0,(%r8)
 movups -16(%rsp),%xmm0
 ret
Ltimer: movq $0,(%rdx)
 ret
Lportrait: movb $0,(%rdx)
 ret
Ltemporary:
 pushfq
 cmpq $0,CNAME(star_frame_heap)(%rip)
 jne Loriginal_temp
 popfq
 jmp Lalloc
Loriginal_temp:
 popfq
 pushq %r15
 pushq %r14
 pushq %r13
 jmp Lpc1006
Lalloc:
 pushfq
 cmpq $0,CNAME(star_heap_ctl)(%rip)
 je Llegacy_alloc
 // The guest hook preserves all registers, including volatile Win64 registers.
 pushq %rbp
 movq %rsp,%rbp
 pushq %rax
 pushq %rcx
 pushq %rdx
 pushq %r8
 pushq %r9
 pushq %r10
 pushq %r11
 andq $-16,%rsp
 subq $128,%rsp
 movaps %xmm0,32(%rsp)
 movaps %xmm1,48(%rsp)
 movaps %xmm2,64(%rsp)
 movaps %xmm3,80(%rsp)
 movaps %xmm4,96(%rsp)
 movaps %xmm5,112(%rsp)
 movq %rdx,%rcx
 movq %r8,%rdx
 movq %r9,%r8
 movq 0x38(%rbp),%r9
 callq CNAME(star_guest_alloc)
 cmpq $2,-24(%rbp)
 je Lpool_done
 movq 0x48(%rbp),%rcx
 movq %rax,(%rcx)
Lpool_done:
 movaps 32(%rsp),%xmm0
 movaps 48(%rsp),%xmm1
 movaps 64(%rsp),%xmm2
 movaps 80(%rsp),%xmm3
 movaps 96(%rsp),%xmm4
 movaps 112(%rsp),%xmm5
 leaq -56(%rbp),%rsp
 popq %r11
 popq %r10
 popq %r9
 popq %r8
 popq %rdx
 popq %rcx
 popq %rax
 popq %rbp
 popfq
 ret
Llegacy_alloc:
 cmpq $2,%rdx
 je Lalloc_done
 ja Lbad
 pushq %rax
 pushq %rcx
 pushq %rdi
 pushq %rsi
 pushq %r10
 movq Lcursor(%rip),%r10
 movq %r8,%rcx
 addq $15,%rcx
 jc Lbad
 andq $-16,%rcx
 jnz Lsize
 movl $16,%ecx
Lsize:
 movq %r10,%rax
 addq %rcx,%rax
 jc Lbad
 cmpq CNAME(heap_end)(%rip),%rax
 ja Lbad
 movq %rax,Lcursor(%rip)
 movq %r10,%rdi
 xorl %eax,%eax
 rep stosb
 cmpq $1,%rdx
 jne Lalloc_out
 movq 0x58(%rsp),%rsi
 testq %rsi,%rsi
 jz Lalloc_out
 movq %r8,%rcx
 cmpq %r9,%rcx
 cmovaq %r9,%rcx
 movq %r10,%rdi
 rep movsb
Lalloc_out:
 movq 0x68(%rsp),%rax
 movq %r10,(%rax)
 popq %r10
 popq %rsi
 popq %rdi
 popq %rcx
 popq %rax
Lalloc_done:
 popfq
 ret
Lbad: ud2
// The game repeatedly fills 4 KiB scratch buffers. Byte-wise rep stosb is
// expensive under Rosetta; fill whole cache lines with SSE2 and keep the
// original shim for small fills. Preserve guest flags and XMM state.
Lmemset:
 pushfq
 cmpq $64,%r8
 jb Lmemset_small
 subq $16,%rsp
 movups %xmm0,(%rsp)
 movzbl %dl,%eax
 imull $0x01010101,%eax,%eax
 movd %eax,%xmm0
 pshufd $0,%xmm0,%xmm0
 pushq %rcx
 pushq %r8
Lmemset_lines:
 movdqu %xmm0,(%rcx)
 movdqu %xmm0,16(%rcx)
 movdqu %xmm0,32(%rcx)
 movdqu %xmm0,48(%rcx)
 addq $64,%rcx
 subq $64,%r8
 cmpq $64,%r8
 jae Lmemset_lines
 // One overlapping store group covers the final 0..63 bytes within bounds.
 movdqu %xmm0,-64(%rcx,%r8)
 movdqu %xmm0,-48(%rcx,%r8)
 movdqu %xmm0,-32(%rcx,%r8)
 movdqu %xmm0,-16(%rcx,%r8)
 popq %r8
 popq %rcx
 movups (%rsp),%xmm0
 addq $16,%rsp
 popfq
 movq %rcx,%rax
 ret
Lmemset_small:
 popfq
 pushq %rcx
 pushq %rdi
 movq %rcx,%rdi
 movq %r8,%rcx
 movq %rdx,%rax
 rep stosb
 popq %rdi
 popq %rcx
 movq %rcx,%rax
 ret
Lmemcpy:
Lmemmove:
 pushfq
 pushq %rcx
 pushq %rsi
 pushq %rdi
 movq %rcx,%rdi
 movq %rdx,%rsi
 movq %r8,%rcx
 cmpq %rsi,%rdi
 jbe Lforward
 leaq -1(%rdi,%rcx),%rdi
 leaq -1(%rsi,%rcx),%rsi
 std
Lforward: rep movsb
 popq %rdi
 popq %rsi
 popq %rcx
 popfq
 movq %rcx,%rax
 ret
Lmemcmp:
 pushfq
 // The entity delta recorder mostly compares equal scalar fields. Compare
 // their exact width without touching adjacent bytes or saving more registers.
 cmpq $4,%r8
 jne Lcmp_other
 movl (%rcx),%eax
 cmpl (%rdx),%eax
 je Lcmp_equal
 jmp Lcmp_bytes
Lcmp_other:
 cmpq $1,%r8
 je Lcmp_one
 cmpq $2,%r8
 je Lcmp_two
 cmpq $8,%r8
 jne Lcmp_bytes
 movq (%rcx),%rax
 cmpq (%rdx),%rax
 jne Lcmp_bytes
Lcmp_equal:
 xorl %eax,%eax
 popfq
 ret
Lcmp_one:
 movb (%rcx),%al
 cmpb (%rdx),%al
 je Lcmp_equal
 sbbq %rax,%rax
 orq $1,%rax
 popfq
 ret
Lcmp_two:
 movw (%rcx),%ax
 cmpw (%rdx),%ax
 je Lcmp_equal
 // Unequal multi-byte values must be ordered by the first differing byte.
Lcmp_bytes:
 pushq %rcx
 pushq %rsi
 pushq %rdi
 movq %rcx,%rsi
 movq %rdx,%rdi
 movq %r8,%rcx
 xorl %eax,%eax
 repe cmpsb
 je Lcompdone
 movl $1,%eax
 ja Lcompdone
 movq $-1,%rax
Lcompdone:
 popq %rdi
 popq %rsi
 popq %rcx
 popfq
 ret
